//! What a meta (or the player) asks of the client's automation by VTank's option names and the
//! bots' command words beyond the four switches: each option a meta sets mapped to one of
//! Pyreal's own settings, with its value read as VTank writes it, and the command words that load a
//! route or a loot profile, force a rebuff or set the attack bar.
//!
//! A meta's settings are in force at once and are not written to the character's files: the
//! player's own settings are what the windows keep. An option or word Pyreal has nothing for is
//! answered with why, never taken silently.

use pyreal_automation::{LineKind, Vital};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_plugin_api::combat::{DamageType, Height};
use pyreal_plugin_api::{BotFeature, Value};
use pyreal_rules::weenie::{bitfield, item_type};

use super::inventory::is_chest;
use super::{files, hunt, Ask, Native};
use crate::botwords::{LootWord, Word};

/// The loot-by-name list as it is said.
fn listed(names: &str) -> &str {
    if names.trim().is_empty() {
        "nothing"
    } else {
        names
    }
}

/// How a VTank option's value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// True or false: `true`, `on`, `yes`, or a number not 0.
    Bool,
    /// A distance: map units up to 1 (as VTank writes them), metres over.
    Metres,
    /// A percent; a fraction under 1 is a share of 100.
    Percent,
    /// Seconds, carried as minutes.
    Minutes,
    /// A whole number, 0 or more.
    Count,
    /// 1 high, 2 medium, 3 low (or the word).
    Height,
    /// A damage type's name, or `any` (`auto`) for none.
    Element,
}

/// Which of Pyreal's settings a VTank option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// One of Auto-Combat's settings, by its name in `auto-combat.toml`.
    Combat(&'static str),
    /// A feature's setting the engine takes (`Automation::set_option`).
    Engine(BotFeature, &'static str),
    /// One of the looter's settings, by its `rynth_` key; `fellows` and `all_corpses` are
    /// VTank's two switches, which together make its Loot From.
    Loot(&'static str),
    /// One of Auto-Heal's lines.
    Heal(&'static str),
    /// The nav reach: how near a route's point (or a leader followed) is reached.
    NavReach,
    /// One of the hunt's switches: opening doors, or a route going ahead of fighting.
    Hunt(&'static str),
    /// Whether buffs are topped up earlier while idle.
    IdleTopUp,
    /// The meta's own switch.
    MetaSwitch,
}

/// A VTank option Pyreal has a setting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting {
    /// VTank's name, lower case.
    pub name: &'static str,
    pub target: Target,
    pub unit: Unit,
}

const fn setting(name: &'static str, target: Target, unit: Unit) -> Setting {
    Setting { name, target, unit }
}

/// VTank's options beyond the four switches that set one of Pyreal's own settings.
pub const SETTINGS: [Setting; 37] = [
    setting(
        "idlepeacemode",
        Target::Combat("peace_when_idle"),
        Unit::Bool,
    ),
    setting("attackdistance", Target::Combat("range"), Unit::Metres),
    setting("approachdistance", Target::Combat("approach"), Unit::Metres),
    setting(
        "castdispelself",
        Target::Heal("cast_dispel_self"),
        Unit::Bool,
    ),
    setting(
        "usedispelitems",
        Target::Heal("use_dispel_items"),
        Unit::Bool,
    ),
    setting(
        "defaultmeleeattackheight",
        Target::Combat("height"),
        Unit::Height,
    ),
    setting("summonpets", Target::Combat("summon"), Unit::Bool),
    setting(
        "petmonsterdensity",
        Target::Combat("pet_monsters"),
        Unit::Count,
    ),
    // RynthAi's own names for the pet settings, and VTank's pet range in map units.
    setting(
        "petminmonsters",
        Target::Combat("pet_monsters"),
        Unit::Count,
    ),
    setting("custompetrange", Target::Combat("pet_range"), Unit::Count),
    setting("petcustomrange", Target::Combat("pet_range"), Unit::Metres),
    setting("petelement", Target::Combat("pet_element"), Unit::Element),
    setting("autoattackpower", Target::Combat("power_auto"), Unit::Bool),
    setting("debuffsonly", Target::Combat("debuffs_only"), Unit::Bool),
    setting("vulnedfirst", Target::Combat("vulned_first"), Unit::Bool),
    setting("lootpriorityboost", Target::Loot("rynth_boost"), Unit::Bool),
    setting("lootfellowcorpses", Target::Loot("fellows"), Unit::Bool),
    setting("lootallcorpses", Target::Loot("all_corpses"), Unit::Bool),
    setting("autostack", Target::Loot("rynth_auto_stack"), Unit::Bool),
    setting("autocram", Target::Loot("rynth_auto_cram"), Unit::Bool),
    setting(
        "lootonlyrarecorpses",
        Target::Loot("rynth_only_rare_corpses"),
        Unit::Bool,
    ),
    setting(
        "combinesalvage",
        Target::Loot("rynth_combine_salvage"),
        Unit::Bool,
    ),
    setting(
        "readunknownscrolls",
        Target::Loot("rynth_read_unknown_scrolls"),
        Unit::Bool,
    ),
    setting(
        "corpseapproachrange-max",
        Target::Loot("rynth_range_max_yards"),
        Unit::Metres,
    ),
    setting("navclosestoprange", Target::NavReach, Unit::Metres),
    setting("opendoors", Target::Hunt("open_doors"), Unit::Bool),
    setting("navpriorityboost", Target::Hunt("boost_nav"), Unit::Bool),
    setting(
        "recharge-norm-hitp",
        Target::Heal("health_below"),
        Unit::Percent,
    ),
    setting(
        "recharge-norm-stam",
        Target::Heal("stamina_below"),
        Unit::Percent,
    ),
    setting(
        "recharge-norm-mana",
        Target::Heal("mana_below"),
        Unit::Percent,
    ),
    setting(
        "recharge-notarg-hitp",
        Target::Heal("health_idle_below"),
        Unit::Percent,
    ),
    setting(
        "recharge-notarg-stam",
        Target::Heal("stamina_idle_below"),
        Unit::Percent,
    ),
    setting(
        "recharge-notarg-mana",
        Target::Heal("mana_idle_below"),
        Unit::Percent,
    ),
    setting(
        "rebufftimeremainingseconds",
        Target::Engine(BotFeature::SelfBuff, "rebuff_minutes"),
        Unit::Minutes,
    ),
    setting(
        "idlebufftopofftimeseconds",
        Target::Engine(BotFeature::SelfBuff, "idle_minutes"),
        Unit::Minutes,
    ),
    setting("idlebufftopoff", Target::IdleTopUp, Unit::Bool),
    setting("enablemeta", Target::MetaSwitch, Unit::Bool),
];

/// VTank's options metas set that Pyreal has nothing for, and why, lower case.
pub const UNAVAILABLE: [(&str, &str); 5] = [
    (
        "dooropenrange",
        "the door range is Door Detection Range in RynthSuite Settings",
    ),
    (
        "dooridrange",
        "Pyreal knows every door near without a range",
    ),
    (
        "stopmacroondeath",
        "what happens after a death is set by Stop Macro On Death in the RynthSuite Settings window",
    ),
    (
        "inventorymanager.treatstackassingleitem",
        "Pyreal has no UtilityBelt inventory manager",
    ),
    (
        "vtank.patchexpressionengine",
        "Pyreal's meta expressions already answer UtilityBelt's functions",
    ),
];

/// UtilityBelt options whose asking is answered as done: nothing in Pyreal needs them.
const NOTHING_TO_DO: [&str; 1] = ["vtank.patchexpressionengine"];

/// The setting VTank's option `name` sets, if Pyreal has one.
#[must_use]
pub fn setting_of(name: &str) -> Option<Setting> {
    let n = name.trim().to_ascii_lowercase();
    SETTINGS.iter().copied().find(|s| s.name == n)
}

/// Why VTank's (or UtilityBelt's) option `name` is not available here: the sentence, or `None`
/// when it is one of Pyreal's settings or switches.
#[must_use]
pub fn unavailable(name: &str) -> Option<String> {
    let n = name.trim().to_ascii_lowercase();
    if setting_of(&n).is_some() || crate::calls::vtank_option(&n).is_some() {
        return None;
    }
    if let Some((_, why)) = UNAVAILABLE.iter().find(|(o, _)| *o == n) {
        return Some(format!("{name} is not available here: {why}."));
    }
    if files::usd::is_vtank_option(&n) {
        return Some(format!(
            "{name} is not available here: Pyreal's automation has no such setting."
        ));
    }
    None
}

/// Whether a meta's Get Option reads option `name` ([`Native::meta_setting_now`] or its switch).
#[must_use]
pub fn reads_back(name: &str) -> bool {
    setting_of(name).is_some()
        || crate::calls::vtank_option(name).is_some()
        || (hunt::is_option(name) && !name.trim().eq_ignore_ascii_case("huntfence"))
}

/// Whether asking for option `name` needs nothing done (said, and taken as done).
#[must_use]
pub fn nothing_to_do(name: &str) -> bool {
    NOTHING_TO_DO.contains(&name.trim().to_ascii_lowercase().as_str())
}

/// True or false as VTank writes it.
pub(crate) fn truth(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" => Some(true),
        "false" | "off" | "no" => Some(false),
        n => n
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .map(|x| x != 0.0),
    }
}

fn number(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

/// `value` read in `unit`: the value in Pyreal's unit, as text (`yes`/`no` for a switch).
///
/// # Errors
/// The value isn't one the unit reads.
pub fn read_value(name: &str, unit: Unit, value: &str) -> Result<String, String> {
    let yes = |b: bool| if b { "yes" } else { "no" }.to_owned();
    let round = |x: f64| (x * 100.0).round() / 100.0;
    match unit {
        Unit::Bool => truth(value)
            .map(yes)
            .ok_or_else(|| format!("{name} is set to true or false, not {value}.")),
        Unit::Metres => number(value)
            .filter(|x| *x >= 0.0)
            .map(|x| round(files::usd::metres(x)).to_string())
            .ok_or_else(|| format!("{name} takes a distance.")),
        Unit::Percent => number(value)
            .map(|p| if p > 0.0 && p < 1.0 { p * 100.0 } else { p })
            .map(|p| p.round().clamp(0.0, 100.0).to_string())
            .ok_or_else(|| format!("{name} takes a percent.")),
        Unit::Minutes => number(value)
            .filter(|s| *s >= 0.0)
            .map(|s| round(s / 60.0).to_string())
            .ok_or_else(|| format!("{name} takes a number of seconds.")),
        Unit::Count => number(value)
            .filter(|n| *n >= 0.0)
            .map(|n| n.round().min(1000.0).to_string())
            .ok_or_else(|| format!("{name} takes a whole number.")),
        Unit::Height => match value.trim().to_ascii_lowercase().as_str() {
            "low" => Ok("low".into()),
            "medium" | "mid" => Ok("medium".into()),
            "high" => Ok("high".into()),
            // Rounded, and one past either end is that end, as RynthAi takes it.
            v => match number(v).map(f64::round) {
                Some(n) if n <= 1.0 => Ok("low".into()),
                Some(n) if n < 3.0 => Ok("medium".into()),
                Some(_) => Ok("high".into()),
                None => Err(format!(
                    "Invalid value for {name}. Enter 1 (low), 2 (medium) or 3 (high) instead of {value}."
                )),
            },
        },
        Unit::Element => match value.trim().to_ascii_lowercase().as_str() {
            "" | "any" | "auto" | "none" => Ok("any".into()),
            v => DamageType::from_key(v)
                .map(|d| d.key().to_owned())
                .ok_or_else(|| format!("{name} is a damage type or any, not {value}.")),
        },
    }
}

/// Who may ask a word of the automation, besides the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// Anyone: it changes nothing.
    Anyone,
    /// A plugin with the permissions of this feature's domains.
    Feature(BotFeature),
    /// Only the client's own meta runner: it starts, stops or chooses the run.
    Runner,
}

/// What the meta runner hears of a [`Word::MetaLine`] it sends on: it carries those out itself, so
/// one that comes back here is a word it has nothing for.
#[must_use]
pub fn sent_on_by_the_runner(line: &str) -> String {
    format!("No response to {line}.")
}

/// Who may ask `word`.
#[must_use]
pub fn asker(word: &Word) -> Asker {
    Asker::Feature(match word {
        Word::MetaLine(_) | Word::Boost { .. } => return Asker::Runner,
        Word::Window(line) if crate::botwords::window_word_acts(line) => return Asker::Runner,
        Word::Window(_) => return Asker::Anyone,
        Word::Get(_)
        | Word::GetSetting(_)
        | Word::Noted(_)
        | Word::Help
        | Word::RouteWay
        | Word::VendorOption(_, None)
        | Word::BuffsLeftOut => return Asker::Anyone,
        Word::Vendor(_) | Word::VendorOption(..) => BotFeature::VendorTrip,
        // It gives the player's items away: the player and the meta runner alone.
        Word::AutoTrade(args) if crate::automation::autotrade::only_reads(args) => {
            return Asker::Anyone
        }
        Word::AutoTrade(_) => return Asker::Runner,
        Word::Loot(LootWord::SalvageState | LootWord::SalvageMainOnly | LootWord::Today(None)) => {
            return Asker::Anyone
        }
        // These destroy the player's items, or widen which: the player and the meta runner.
        Word::Loot(
            LootWord::SalvageCarried(true) | LootWord::Set("rynth_salvage_main_only", _),
        ) => return Asker::Runner,
        Word::PetElement(None) | Word::PetsWindow(_) => return Asker::Anyone,
        Word::PetElement(Some(_)) => BotFeature::Combat,
        Word::Ammo(args) if super::ammo_words::only_reads(args) => return Asker::Anyone,
        Word::Ammo(_) => BotFeature::Combat,
        // The status reads; the rest choose which meta runs.
        Word::MetaMgr(args) if super::meta_schedule::word_only_reads(args) => return Asker::Anyone,
        Word::MetaMgr(_) => return Asker::Runner,
        // The lists read; the rest change the player's commands or send one.
        Word::Timed(args) if super::timed::word_only_reads(args) => return Asker::Anyone,
        Word::Timed(_) => return Asker::Runner,
        Word::Gear(args) if super::active_gear::word_only_reads(args) => return Asker::Anyone,
        Word::Gear(_) => return Asker::Runner,
        // The status and lists read; the rest run the player's shop.
        Word::TradeShop(args) if super::trade_shop::only_reads(args) => return Asker::Anyone,
        Word::TradeShop(_) => return Asker::Runner,
        Word::Kits(args) if super::crafting::kits_only_reads(args) => return Asker::Anyone,
        Word::Kits(_) => BotFeature::Macros,
        Word::Tinker(args) if super::tinkering::only_calculates(args) => return Asker::Anyone,
        Word::Tinker(_) => BotFeature::Macros,
        Word::AutoConfirm(args) if super::crafting::autoconfirm_only_reads(args) => {
            return Asker::Anyone
        }
        Word::AutoConfirm(_) => return Asker::Runner,
        Word::HealOthers(Some(crate::botwords::HealOthersWord::Status)) => return Asker::Anyone,
        Word::HealOthers(_) => BotFeature::Vitals,
        Word::Switch(_, super::ra_words::SwitchTo::Read) | Word::Power(None) | Word::MetaList => {
            return Asker::Anyone
        }
        Word::Switch(s, _) => s.feature,
        Word::MeleeHeight(_) | Word::Power(_) => BotFeature::Combat,
        Word::BuffProfile(name) if name.is_empty() || name.eq_ignore_ascii_case("list") => {
            return Asker::Anyone
        }
        Word::BuffProfile(_) => BotFeature::SelfBuff,
        Word::Profile(args) if super::ra_words::profile_only_reads(args) => return Asker::Anyone,
        // A profile holds every feature's settings: the player and the meta runner.
        Word::Profile(_) => return Asker::Runner,
        Word::Set(f, _) => *f,
        Word::Follow(super::following::FollowAsk::Status) => return Asker::Anyone,
        Word::Follow(_) => BotFeature::Follow,
        Word::HuntWord(args) if super::hunt_words::only_reads(args) => return Asker::Anyone,
        Word::Hunt(..) | Word::HuntWord(_) => BotFeature::CombatRoam,
        Word::NavLoad(_) | Word::ReverseRoute(_) => BotFeature::CombatRoute,
        // The status reads; the rest walk the character.
        Word::DunNav {
            explore: true,
            args,
        } if args
            .first()
            .is_some_and(|a| a.eq_ignore_ascii_case("status")) =>
        {
            return Asker::Anyone
        }
        Word::DunNav { .. } => BotFeature::CombatRoute,
        Word::DunHunt(args)
            if args
                .first()
                .is_some_and(|a| a.eq_ignore_ascii_case("status")) =>
        {
            return Asker::Anyone
        }
        Word::DunHunt(_) => BotFeature::CombatRoute,
        Word::Camp(args) if super::camp::only_reads(args) => return Asker::Anyone,
        Word::Camp(_) => BotFeature::CombatRoute,
        // The lists read; the rest change what the patrol keeps out of.
        Word::Hazard(args) if super::hazard_words::only_reads(args) => return Asker::Anyone,
        Word::Hazard(_) => BotFeature::CombatRoute,
        // Info and where read; the rest write a route file.
        Word::DunRoute {
            patrol_save: false,
            args,
        } if args
            .first()
            .is_some_and(|a| a.eq_ignore_ascii_case("where") || a.eq_ignore_ascii_case("info")) =>
        {
            return Asker::Anyone
        }
        Word::DunRoute { .. } | Word::DunNavTo { .. } => BotFeature::CombatRoute,
        // The lists and the trail's state read; the rest change routes and their files.
        Word::Nav { verb, args } if super::navwords::only_reads(verb, args) => {
            return Asker::Anyone
        }
        Word::Nav { .. } => BotFeature::CombatRoute,
        Word::RynthSort(words) if super::rynth_sort::only_reads(words) => return Asker::Anyone,
        Word::RynthOracle(_) | Word::RynthVision(_) => return Asker::Anyone,
        Word::LootLoad(_) | Word::Loot(_) | Word::RynthSort(_) => BotFeature::Loot,
        Word::ForceBuff(_) => BotFeature::SelfBuff,
        Word::NoRecharge { .. } | Word::Vitals { .. } => BotFeature::Vitals,
        Word::Scribe(_) => BotFeature::Macros,
        Word::AttackBar(_) => BotFeature::Combat,
        Word::Setting(name, _) => match setting_of(name).map(|s| s.target) {
            Some(Target::Combat(_)) => BotFeature::Combat,
            Some(Target::Engine(f, _)) => f,
            Some(Target::Loot(_)) => BotFeature::Loot,
            Some(Target::Heal(_)) => BotFeature::Vitals,
            Some(Target::NavReach | Target::Hunt(_)) => BotFeature::CombatRoute,
            Some(Target::IdleTopUp) => BotFeature::SelfBuff,
            Some(Target::MetaSwitch) | None => return Asker::Runner,
        },
        Word::Start
        | Word::Stop
        | Word::Pause(_)
        | Word::Panic
        | Word::MetaLoad(_)
        | Word::MetaState(_) => return Asker::Runner,
    })
}

/// The vitals Replenish Vitals switches, in the order of `HealInForce::held`.
const VITALS: [&str; 3] = ["health", "stamina", "mana"];

/// The vitals marked in `which` in a few words: "health", "stamina and mana".
fn vitals_named(which: [bool; 3]) -> String {
    let names: Vec<&str> = which
        .iter()
        .zip(VITALS)
        .filter(|(on, _)| **on)
        .map(|(_, n)| n)
        .collect();
    match names.as_slice() {
        [] => "nothing".to_owned(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} and {b}"),
        _ => "health, stamina and mana".to_owned(),
    }
}

/// `s` with its first letter a capital, to start a sentence.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The file in `names` that `name` names: the same, any case, with or without `ext`.
fn file_named(names: &[String], name: &str, ext: &str) -> Option<String> {
    let want = name.trim().trim_matches('"').to_lowercase();
    let with_ext = if want.ends_with(&format!(".{ext}")) {
        want.clone()
    } else {
        format!("{want}.{ext}")
    };
    names
        .iter()
        .find(|n| n.to_lowercase() == with_ext || n.to_lowercase() == want)
        .cloned()
}

impl Native {
    /// RynthAi's `NextPriority`: the boosts named set, or with nothing said on unless they are on
    /// already.
    fn boost(&mut self, nav: bool, loot: bool, on: Option<bool>) -> Result<String, String> {
        let boosts = [
            (nav, "NavPriorityBoost", "Boost Nav Priority"),
            (loot, "LootPriorityBoost", "Boost Loot Priority"),
        ];
        let asked = || boosts.iter().filter(|b| b.0);
        let on = on.unwrap_or_else(|| {
            !asked().all(|b| self.meta_setting_now(b.1) == Some(Value::Bool(true)))
        });
        let value = if on { "true" } else { "false" };
        let mut said = Vec::new();
        for (_, setting, name) in asked() {
            self.meta_setting(setting, value)?;
            said.push(format!("{name} is {}.", if on { "on" } else { "off" }));
        }
        Ok(said.join(" "))
    }

    /// A command word, read by [`crate::botwords::read`], carried out: what to tell the player
    /// (or the meta's log). `by_meta`: the client's meta runner asked it, so an option line rests
    /// or wakes a feature for the meta rather than switching it.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn answer_word(&mut self, verb: &str, word: Word, by_meta: bool) -> Result<String, String> {
        // With the Automations switch off, a word that would start or carry on says so.
        if !self.engine.is_allowed()
            && (matches!(
                word,
                Word::Start
                    | Word::Set(_, true)
                    | Word::MetaLoad(_)
                    | Word::MetaState(_)
                    | Word::Hunt(..)
                    | Word::NavLoad(_)
                    | Word::ForceBuff(true)
                    | Word::DunNavTo { .. }
            ) || matches!(&word, Word::Vendor(w) if w.acts())
                || matches!(&word, Word::DunNav { args, .. } if !args.first().is_some_and(|a| {
                    ["stop", "status", "done"].iter().any(|w| a.eq_ignore_ascii_case(w))
                }))
                || matches!(&word, Word::HuntWord(args) if args.first().is_none_or(|a| {
                    ["start", "on"].iter().any(|w| a.eq_ignore_ascii_case(w))
                }))
                || matches!(&word, Word::DunHunt(args) if !args.first().is_some_and(|a| {
                    ["stop", "off", "status"].iter().any(|w| a.eq_ignore_ascii_case(w))
                }))
                || matches!(&word, Word::Camp(args) if super::camp::starts(args)))
        {
            return Err(pyreal_automation::AUTOMATIONS_OFF.to_owned());
        }
        let any_on = BotFeature::ALL.iter().any(|f| self.engine.is_on(*f));
        let onoff = |on: bool| if on { "on" } else { "off" };
        match word {
            // A route's line, or a timed one: as the meta's own, with its variables, while one is on.
            Word::MetaLine(line) if !by_meta => {
                let tell = self.engine.meta().is_none();
                self.metas.run_line(&line, tell).map(|()| String::new())
            }
            Word::MetaLine(line) => Err(sent_on_by_the_runner(&line)),
            // The window that answers it says what comes of it.
            Word::Window(line) => {
                if self.window_lines.len() < 8 {
                    self.window_lines.push(line);
                }
                Ok(String::new())
            }
            Word::RynthSort(words) => self.sort_word(&words),
            Word::RynthOracle(words) => {
                if self.oracle_words.len() < 8 {
                    self.oracle_words.push(words);
                }
                Ok(String::new())
            }
            Word::RynthVision(words) => {
                if self.vision_words.len() < 8 {
                    self.vision_words.push(words);
                }
                Ok(String::new())
            }
            Word::Help => Ok(crate::botwords::help().to_owned()),
            Word::ReverseRoute(want) => self.reverse_route(want),
            Word::RouteWay => Ok(if self.hunt.reversed() {
                "Following the route in reverse.".into()
            } else {
                "Following the route in its original direction.".into()
            }),
            Word::Boost { nav, loot, on } => self.boost(nav, loot, on),
            Word::Start if !any_on && self.engine.meta().is_none() && !self.run_waits() => {
                self.ask(Ask::Resume);
                Err("Nothing is switched on. Switch features on in RynthAi, or with /vt opt set EnableCombat true.".to_owned())
            }
            Word::Start => {
                self.ask(Ask::Resume);
                Ok("Automation carries on.".to_owned())
            }
            Word::Stop => {
                self.ask(Ask::PauseByCommand { by_meta });
                Ok(format!("Automation is stopped until /{verb} start."))
            }
            Word::Pause(secs) => {
                self.ask(Ask::PauseFor(secs));
                Ok(format!("Automation is paused for {secs} seconds."))
            }
            Word::Panic => {
                self.ask(Ask::Panic);
                Ok("Automation is off, at peace.".to_owned())
            }
            // EnableNav, RynthAi's one switch of whatever moves the character.
            Word::Set(BotFeature::CombatRoute, on) if !by_meta || self.engine.meta().is_none() => {
                self.asks.push(Ask::Navigation(on));
                Ok(format!("Navigation is now {}.", onoff(on)))
            }
            Word::Get(BotFeature::CombatRoute) => {
                Ok(format!("Navigation is {}.", onoff(self.navigation_on())))
            }
            Word::Follow(ask) => {
                self.follow(ask, by_meta);
                Ok(String::new())
            }
            Word::Set(f, on) => {
                if by_meta && self.engine.meta().is_some() {
                    self.engine.meta_option(&mut self.world, f, on)?;
                } else {
                    self.ask(Ask::Switch(f, on));
                }
                Ok(format!("{} is now {}.", f.name(), onoff(on)))
            }
            Word::Get(f) => Ok(format!("{} is {}.", f.name(), onoff(self.engine.is_on(f)))),
            Word::GetSetting(name) => {
                let v = self.meta_setting_now(&name).ok_or_else(|| {
                    format!("Pyreal cannot retrieve the current value of {name}.")
                })?;
                Ok(format!("{name} is {}.", crate::calls::value_text(Some(&v))))
            }
            Word::MetaLoad(name) => self.meta_load(&name),
            Word::MetaState(state) => self.meta_go_to(&state),
            Word::Hunt(option, value) => self.hunt_option(&option, &value),
            Word::HuntWord(args) => self.hunt_word(&args),
            Word::NavLoad(name) => self.nav_load(&name, false),
            Word::LootLoad(name) => self.loot_load(&name),
            Word::ForceBuff(on) => self.force_buff(on),
            Word::BuffsLeftOut => {
                self.ask_left_out();
                Ok(String::new())
            }
            Word::AttackBar(bar) => self.attack_bar(bar),
            Word::Setting(name, value) => self.meta_setting(&name, &value),
            Word::Vendor(word) => self.vendor_word(word),
            Word::VendorOption(key, value) => self.vendor_option(key, value.as_deref()),
            Word::Noted(said) => Ok(said),
            Word::Loot(word) => self.loot_word(word, None),
            Word::Scribe(word) => self.scribe_word(word, None),
            Word::AutoTrade(args) => self.trade_command(&args, !by_meta),
            Word::DunNav {
                explore: true,
                args,
            } => Ok(self.dun_explore_word(&args)),
            Word::DunNav { explore: false, .. } => {
                self.want_patrol();
                Ok(String::new())
            }
            Word::DunHunt(args) => Ok(self.dun_hunt_word(&args)),
            Word::Camp(args) => self.camp_word(&args),
            Word::Hazard(args) => self.hazard_word(&args, None, None),
            Word::DunRoute { patrol_save, args } => self.dun_route_word(patrol_save, &args),
            Word::DunNavTo { coords, args } => self.dun_nav_to_word(coords, &args),
            Word::Nav { verb, args } => self.nav_word(&verb, &args),
            Word::NoRecharge { vitals, on } => self.no_recharge(vitals, on),
            Word::PetElement(arg) => self.pet_element_word(arg.as_deref()),
            Word::Ammo(args) => self.ammo_word(&args),
            Word::MetaMgr(args) => self.meta_manager_word(&args),
            Word::Timed(args) => self.timed_word(&args),
            Word::Gear(args) => self.gear_word(&args),
            Word::TradeShop(args) => self.trade_shop_word(&args, !by_meta),
            Word::Kits(args) => self.kits_word(&args),
            Word::Tinker(args) => self.tinker_word(&args),
            Word::AutoConfirm(args) => self.autoconfirm_word(&args),
            Word::HealOthers(how) => self.heal_others_word(how),
            Word::Switch(s, to) => self.switch_word(s, to),
            Word::MeleeHeight(h) => self.melee_height_word(h),
            Word::Power(to) => self.power_word(to),
            Word::BuffProfile(name) => self.buff_profile_word(&name),
            Word::Profile(args) => self.profile_word(&args),
            Word::MetaList => Ok(self.meta_list_word()),
            // The window opens or closes, which says it.
            Word::PetsWindow(how) => {
                self.pets_window = Some(how);
                Ok(String::new())
            }
            // Auto-Heal says what came of it once it has done it, as RynthAi's vitals step does.
            Word::Vitals { key, value } => {
                if let Some(why) = self.refusal(BotFeature::Vitals) {
                    return Err(why);
                }
                self.set_option(BotFeature::Vitals, key, value);
                Ok(String::new())
            }
        }
    }

    /// RynthAi's `/ra healothers`: Heal Others on, off or toggled, kept in the character's file;
    /// or its lines, its range and the fellows known.
    ///
    /// # Errors
    /// The world does not allow Auto-Heal, or the setting was not kept.
    pub fn heal_others_word(
        &mut self,
        how: Option<crate::botwords::HealOthersWord>,
    ) -> Result<String, String> {
        use crate::botwords::HealOthersWord as H;
        let s = &self.in_force.heal;
        let on = match how {
            Some(H::Status) => return Ok(self.heal_others_status()),
            Some(H::On) => true,
            Some(H::Off) => false,
            None => !s.heal_others,
        };
        self.set_heal("heal_others", if on { "yes" } else { "no" })?;
        let s = &self.in_force.heal;
        Ok(if on {
            format!(
                "Heal Others is enabled. Cast Heal Other below {}% health, Revitalize Other below \
                 {}% stamina and Infuse Mana Other below {}% mana. A threshold of 0 disables that \
                 spell. Range: {} m.",
                s.health_others_below, s.stamina_others_below, s.mana_others_below, s.others_range
            )
        } else {
            "Heal Others is disabled.".to_owned()
        })
    }

    /// `/ra healothers status`.
    fn heal_others_status(&self) -> String {
        let s = &self.in_force.heal;
        let mut out = format!(
            "Heal Others is {}. Health threshold: {}%. Stamina threshold: {}%. Mana threshold: \
             {}%. Infuse Mana Other requires your mana to exceed {}%. Range: {} m.",
            if s.heal_others { "enabled" } else { "disabled" },
            s.health_others_below,
            s.stamina_others_below,
            s.mana_others_below,
            s.infuse_own_mana_above,
            s.others_range
        );
        let tops: Vec<String> = pyreal_automation::Vital::ALL
            .iter()
            .filter(|v| s.others_to(**v) > 0)
            .map(|v| format!("{} to {}%", v.name(), s.others_to(*v)))
            .collect();
        if !tops.is_empty() {
            out.push_str(&format!(" Top Off targets: {}.", tops.join(", ")));
        }
        let mates: Vec<String> = self
            .world
            .obs
            .party
            .as_deref()
            .into_iter()
            .flat_map(|p| p.mates.iter())
            .filter(|m| m.fellow || m.local)
            .map(|m| {
                let pct = |v| {
                    m.vitals
                        .and_then(|x| x.percent(v))
                        .map_or_else(|| "?".to_owned(), |p| format!("{p}%"))
                };
                format!(
                    "{}: health {}, stamina {}, mana {}{}",
                    m.name,
                    pct(pyreal_automation::Vital::Health),
                    pct(pyreal_automation::Vital::Stamina),
                    pct(pyreal_automation::Vital::Mana),
                    if m.in_view { "" } else { ", not in view" }
                )
            })
            .collect();
        if mates.is_empty() {
            out.push_str(" No fellowship members or other local characters detected.");
        } else {
            out.push_str(&format!(
                " Fellowship members and other local characters: {}.",
                mates.join("; ")
            ));
        }
        out
    }

    /// RynthAi's `/ra petelement`. With nothing, the Pet element setting and what each essence on
    /// the Items list deals. With `any` or a damage type, the setting, kept in the character's
    /// files.
    ///
    /// # Errors
    /// The word is no damage type, or the world does not allow Auto-Combat.
    pub fn pet_element_word(&mut self, arg: Option<&str>) -> Result<String, String> {
        const USAGE: &str = "/ra petelement [status | any | fire | cold | acid | lightning | \
                             nether | slash | pierce | bludgeon]";
        let Some(arg) = arg else {
            let s = self.combat.settings();
            let mut lines = vec![match s.pet_element {
                Some(d) => format!(
                    "Pet element is {}. /ra petelement any goes back to each monster's own choice.",
                    d.name()
                ),
                None => "Pet element is any, so each monster's own choice stands. \
                         /ra petelement <element> sets one."
                    .to_owned(),
            }];
            let field = self.world.obs.field.clone();
            for name in s.pets.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                let carried = field
                    .as_deref()
                    .and_then(|f| f.pets.iter().find(|p| p.name.eq_ignore_ascii_case(name)));
                let element =
                    carried.map_or_else(|| super::combat::pet_element(0, name), |p| p.element);
                lines.push(match element {
                    Some(d) => format!("  {name} deals {}.", d.name()),
                    None => format!("  {name} deals an element not known."),
                });
            }
            if lines.len() == 1 {
                lines.push(
                    "  No pet essence is listed. Tick them as pets in the Items window.".to_owned(),
                );
            }
            return Ok(lines.join("\n"));
        };
        let element = match arg.trim().to_ascii_lowercase().as_str() {
            "any" | "auto" => None,
            "frost" => Some(DamageType::Cold),
            a => Some(
                DamageType::from_key(a).ok_or_else(|| format!("{arg} is no element. {USAGE}"))?,
            ),
        };
        if let Some(why) = self.refusal(BotFeature::Combat) {
            return Err(why);
        }
        self.set_pets_and_kite(&super::combat::PetsAndKite::PetElement(element));
        Ok(match element {
            Some(d) => format!(
                "Pet element is {}. A {} essence is summoned first unless the monster has a rule \
                 of its own.",
                d.name(),
                d.name()
            ),
            None => "Pet element is any, so each monster's own choice stands. That is its \
                     Monsters rule, then its weakness."
                .to_owned(),
        })
    }

    /// RynthAi's `/ra norecharge`: hold or release the recharge (Replenish Vitals) for `vitals` (health,
    /// stamina, mana). With no `on` it toggles: for all three, any held releases them all and
    /// none held holds them all. For one, it turns over.
    ///
    /// # Errors
    /// The world does not allow Auto-Heal.
    pub fn no_recharge(&mut self, vitals: [bool; 3], on: Option<bool>) -> Result<String, String> {
        let held = self.in_force.held;
        let all = vitals == [true; 3];
        let on = on.unwrap_or_else(|| {
            if all {
                !held.contains(&true)
            } else {
                vitals.iter().zip(held).all(|(v, h)| !v || !h)
            }
        });
        let key = if on {
            "hold_recharge"
        } else {
            "resume_recharge"
        };
        if all {
            self.set_heal(key, "all")?;
        } else {
            for (v, name) in vitals.iter().zip(VITALS) {
                if *v {
                    self.set_heal(key, name)?;
                }
            }
        }
        let these = vitals_named(vitals);
        let now = self.in_force.held;
        Ok(if on {
            format!(
                "{} won't be recharged for now. Emergency Heal At still heals, and your settings \
                 are kept. To recharge again, tick its box under Replenish Vitals in the \
                 RynthAi panel's Recharge drawer, or type /ra norecharge.",
                capital(&these)
            )
        } else if now.contains(&true) {
            let verb = if now.iter().filter(|h| **h).count() > 1 {
                "are"
            } else {
                "is"
            };
            format!(
                "Recharge is back on for {these}, with your settings as they were. {} {verb} \
                 still held.",
                capital(&vitals_named(now))
            )
        } else {
            format!("Recharge is back on for {these}, with your settings as they were.")
        })
    }

    /// One of RynthAi's looting words. `frame` is the game as the player typing it sees it,
    /// which the words about the selected object need.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn loot_word(
        &mut self,
        word: LootWord,
        frame: Option<&HookFrame<'_>>,
    ) -> Result<String, String> {
        const TYPE_IT: &str = "Type this one yourself. It is about what you have selected.";
        // The value as the settings file holds it.
        let value = |v: &str| match v {
            "yes" => toml::Value::Boolean(true),
            "no" => toml::Value::Boolean(false),
            _ => v
                .parse::<i64>()
                .map(toml::Value::Integer)
                .or_else(|_| v.parse::<f64>().map(toml::Value::Float))
                .unwrap_or_else(|_| toml::Value::String(v.to_owned())),
        };
        let settings = self.rynth_loot_choice();
        match word {
            LootWord::Why => {
                let frame = frame.ok_or(TYPE_IT)?;
                let item = frame.view.selection().ok_or("Select an item first.")?;
                let named = super::items::stone_names(&super::items::assist_rows(
                    &self.doc.section("items"),
                ));
                let mut lines = self.looting.why(frame, &settings, &named, item);
                // What the looter itself said when it left one.
                if let Some(w) = frame.world.weenie(item) {
                    let left = format!("Left the {} in ", w.pwd.name);
                    lines.extend(
                        self.engine
                            .log()
                            .lines()
                            .filter(|l| l.kind == LineKind::Note && l.text.starts_with(&left))
                            .map(|l| l.text.clone())
                            .collect::<Vec<_>>()
                            .pop(),
                    );
                }
                Ok(lines.join("\n"))
            }
            LootWord::Set(key, v) => {
                self.set_rynth_loot(key, value(&v))?;
                Ok(format!("{key} is now {}.", listed(&v)))
            }
            LootWord::Name(name, add) => {
                let mut names: Vec<&str> = settings
                    .loot_names
                    .split('|')
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(name.trim()))
                    .collect();
                if add {
                    names.push(name.trim());
                }
                let names = names.join(" | ");
                self.set_rynth_loot("rynth_loot_names", toml::Value::String(names.clone()))?;
                Ok(format!("Loot by name: {}", listed(&names)))
            }
            LootWord::Names => Ok(format!(
                "Loot by name, within {} yards: {}",
                settings.loot_name_radius_yards,
                listed(&settings.loot_names)
            )),
            LootWord::PickChest | LootWord::PickKey => {
                let frame = frame.ok_or(TYPE_IT)?;
                let chest = word == LootWord::PickChest;
                let id = frame.view.selection().ok_or(if chest {
                    "Select the chest first."
                } else {
                    "Select the key in your pack first."
                })?;
                let w = frame.world.weenie(id).ok_or("Select it again.")?;
                if chest && !(w.pwd.obj_type & item_type::CONTAINER != 0 && is_chest(w)) {
                    return Err("That is not a chest.".to_owned());
                }
                if !chest
                    && (w.pwd.obj_type & item_type::KEY == 0
                        || w.pwd.bitfield & bitfield::LOCKPICK != 0)
                {
                    return Err("That is not a key.".to_owned());
                }
                let name = w.pwd.name.clone();
                let key = if chest { "rynth_chest" } else { "rynth_key" };
                self.engine
                    .set_option(BotFeature::Loot, key, &format!("{} {name}", id.0))?;
                Ok(format!(
                    "The {} is the {name}.",
                    if chest { "chest" } else { "key" }
                ))
            }
            LootWord::ChestRun(start) => {
                if !start && !self.chest_seen().running {
                    return Err("The chest looter is not running.".to_owned());
                }
                if start && !self.engine.is_allowed() {
                    return Err("The chest looter needs RynthSuite turned on.".to_owned());
                }
                let run = if start { "start" } else { "stop" };
                self.engine
                    .set_option(BotFeature::Loot, "rynth_chest_run", run)?;
                // It says itself that it stopped.
                Ok(match (start, self.engine.hard_stop()) {
                    (true, None) => "The chest looter starts.",
                    (true, Some(_)) => {
                        "The chest looter is ready. Automation stopped itself, so it starts once you start the macro."
                    }
                    (false, _) => "",
                }
                .to_owned())
            }
            LootWord::Now(key) => {
                self.engine.set_option(BotFeature::Loot, key, "now")?;
                Ok("Auto-Loot does it when nothing else needs it.".to_owned())
            }
            LootWord::SalvageCarried(force) => {
                if !self.engine.is_on(BotFeature::Loot) {
                    return Err("Switch Auto-Loot on first. It does the salvaging.".to_owned());
                }
                let how = if force { "force" } else { "list" };
                self.engine
                    .set_option(BotFeature::Loot, "rynth_salvage_now", how)?;
                Ok("Looking your packs over for salvage.".to_owned())
            }
            LootWord::SalvageState => Ok(self.salvage_seen().lines().join("\n")),
            LootWord::Today(clear) => Ok(self.loot_today(clear)),
            LootWord::SalvageMainOnly => Ok(format!(
                "AutoSalvage.OnlyFromMainPack is {}.",
                settings.salvage_main_only
            )),
        }
    }

    /// What an option just changed of Auto-Combat, from `was`, is the meta's and not kept.
    fn note_combat_set_by_meta(&mut self, was: &pyreal_automation::CombatSettings) {
        let now = super::combat::by_key(&self.combat.settings());
        let was = super::combat::by_key(was);
        for k in was.keys().chain(now.keys()) {
            if was.get(k) != now.get(k) {
                let set = self
                    .metas
                    .combat_set
                    .entry(k.clone())
                    .or_insert_with(|| (None, was.get(k).cloned()));
                set.0 = now.get(k).cloned();
            }
        }
    }

    /// VTank's option `name` (one of [`SETTINGS`]) set to `value` as VTank writes it: in force at
    /// once, not kept in the character's files. The line saying what it is now.
    ///
    /// # Errors
    /// The option is not one Pyreal has, the value doesn't read, or the setting was not taken.
    pub fn meta_setting(&mut self, name: &str, value: &str) -> Result<String, String> {
        let Some(s) = setting_of(name) else {
            return Err(unavailable(name).unwrap_or_else(|| {
                format!("{name} is not an option this client's automation has.")
            }));
        };
        let v = read_value(name, s.unit, value)?;
        let num = || v.parse::<f64>().unwrap_or(0.0);
        match s.target {
            Target::Combat(key) => {
                let mut c = self.combat.settings();
                #[allow(clippy::cast_possible_truncation)]
                let said = match key {
                    "range" => {
                        c.range = (num() as f32).clamp(2.0, super::combat::MAX_RANGE);
                        format!("Auto-Combat's range is {} meters.", c.range)
                    }
                    "height" => {
                        c.height = match v.as_str() {
                            "high" => Height::High,
                            "low" => Height::Low,
                            _ => Height::Medium,
                        };
                        format!("Auto-Combat attacks {v}.")
                    }
                    "summon" => {
                        c.summon = v == "yes";
                        format!("Summoning pets is {}.", if c.summon { "on" } else { "off" })
                    }
                    "pet_monsters" => {
                        let r = pyreal_automation::PET_MONSTERS;
                        c.pet_monsters = u32::try_from(pyreal_primitives::num::to_i64_f64(num()))
                            .unwrap_or(1)
                            .clamp(*r.start(), *r.end());
                        format!("A pet is summoned with {} monsters near.", c.pet_monsters)
                    }
                    "pet_range" => {
                        let r = pyreal_automation::PET_RANGE;
                        c.pet_range = (num() as f32).clamp(*r.start(), *r.end());
                        format!(
                            "Monsters are counted for a pet within {} meters.",
                            c.pet_range
                        )
                    }
                    "pet_element" => {
                        c.pet_element = DamageType::from_key(&v);
                        match c.pet_element {
                            Some(d) => format!("Pets of {} are summoned first.", d.name()),
                            None => "Pets of any element are summoned.".to_owned(),
                        }
                    }
                    "approach" => {
                        let (near, far) = super::combat::APPROACH_RANGE;
                        c.approach = (num() as f32).clamp(near, far);
                        format!("Auto-Combat's approach range is {} meters.", c.approach)
                    }
                    "peace_when_idle" => {
                        c.peace_when_idle = v == "yes";
                        format!(
                            "Peace Mode When Idle is {}.",
                            if c.peace_when_idle { "on" } else { "off" }
                        )
                    }
                    "debuffs_only" => {
                        c.debuffs_only = v == "yes";
                        format!(
                            "Debuffs Only is {}.",
                            if c.debuffs_only { "on" } else { "off" }
                        )
                    }
                    "vulned_first" => {
                        c.vulned_first = v == "yes";
                        format!(
                            "Vulned Monsters First is {}.",
                            if c.vulned_first { "on" } else { "off" }
                        )
                    }
                    _ => {
                        c.power_auto = v == "yes";
                        format!(
                            "Auto-Combat's power is {}.",
                            if c.power_auto { "automatic" } else { "set" }
                        )
                    }
                };
                let was = self.combat.settings();
                self.combat.set_settings(c);
                self.note_combat_set_by_meta(&was);
                Ok(said)
            }
            Target::Loot(key) => {
                let (key, v) = match key {
                    "rynth_range_max_yards" => {
                        (key, ((num() / 0.9144 * 10.0).round() / 10.0).to_string())
                    }
                    "fellows" | "all_corpses" => {
                        let on = v == "yes";
                        if key == "fellows" {
                            self.vtank_loot_from.0 = Some(on);
                        } else {
                            self.vtank_loot_from.1 = Some(on);
                        }
                        let was = self.rynth_loot_choice().loot_from;
                        let all = self
                            .vtank_loot_from
                            .1
                            .unwrap_or(was == pyreal_automation::LootFrom::AllCorpses);
                        let fellows = self
                            .vtank_loot_from
                            .0
                            .unwrap_or(was != pyreal_automation::LootFrom::MyKills);
                        let from = if all {
                            "all corpses"
                        } else if fellows {
                            "fellowship"
                        } else {
                            "my kills"
                        };
                        ("rynth_loot_from", from.to_owned())
                    }
                    _ => (key, v),
                };
                self.engine.set_option(BotFeature::Loot, key, &v)?;
                let saved = self.doc.section("auto_loot").get(key).cloned();
                self.metas.loot_set.insert(key, (v.clone(), saved));
                Ok(format!("Auto-Loot's {key} is {v}."))
            }
            Target::Engine(f, key) => {
                self.engine.set_option(f, key, &v)?;
                if f == BotFeature::SelfBuff {
                    let d = std::time::Duration::from_secs_f64((num() * 60.0).max(0.0));
                    if key == "rebuff_minutes" {
                        self.in_force.buff.rebuff_before = d;
                    } else {
                        self.in_force.buff.idle_top_up = d;
                    }
                }
                Ok(format!("{}'s {key} is {v}.", f.name()))
            }
            Target::Heal(key) => {
                self.engine.set_option(BotFeature::Vitals, key, &v)?;
                self.in_force.heal.set(key, &v)?;
                let percent = if s.unit == Unit::Percent {
                    " percent"
                } else {
                    ""
                };
                Ok(format!("Auto-Heal's {key} is {v}{percent}."))
            }
            Target::NavReach => {
                let (near, far) = hunt::NAV_REACH;
                #[allow(clippy::cast_possible_truncation)]
                let m = (num() as f32).clamp(near, far);
                self.engine
                    .set_option(BotFeature::Follow, "range", &m.to_string())?;
                let mut w = self.where_to_hunt.clone();
                w.arrive = m;
                self.hunt.set_settings(w.settings());
                Ok(format!("The nav reach is {m} meters."))
            }
            Target::Hunt(key) => {
                let on = v == "yes";
                let said = if key == "open_doors" {
                    self.where_to_hunt.open_doors = on;
                    "Opening doors while navigating"
                } else {
                    self.where_to_hunt.boost_nav = on;
                    "Boost nav priority"
                };
                // A nav reach the meta set stays in force.
                let mut settings = self.where_to_hunt.settings();
                settings.arrive = self.hunt.settings().arrive;
                self.hunt.set_settings(settings);
                Ok(format!("{said} is {}.", if on { "on" } else { "off" }))
            }
            Target::IdleTopUp => {
                // Off: buffs are cast again at the regular line while idle too.
                let minutes = if v == "yes" {
                    let file = self.buff_settings_file().idle_top_up;
                    let line = if file.is_zero() {
                        self.in_force.buff.rebuff_before + self.idle_margin_kept()
                    } else {
                        file
                    };
                    line.as_secs_f64() / 60.0
                } else {
                    0.0
                };
                self.engine.set_option(
                    BotFeature::SelfBuff,
                    "idle_minutes",
                    &minutes.to_string(),
                )?;
                self.in_force.buff.idle_top_up = std::time::Duration::from_secs_f64(minutes * 60.0);
                Ok(format!(
                    "Auto-Buff's idle top up is {}.",
                    if v == "yes" { "on" } else { "off" }
                ))
            }
            Target::MetaSwitch => {
                self.meta_ask(super::metas::MetaAsk::Switch(v == "yes"))?;
                Ok(format!(
                    "The meta is {}.",
                    if v == "yes" { "on" } else { "off" }
                ))
            }
        }
    }

    /// Auto-Loot's settings as they are in force: the character's, with what a meta set over them
    /// since the player last changed them.
    fn loot_now(&self) -> pyreal_automation::RynthSettings {
        let mut s = self.rynth_loot_choice();
        let saved = self.doc.section("auto_loot");
        for (key, (v, was)) in &self.metas.loot_set {
            if saved.get(*key) == was.as_ref() {
                let _ = s.set(key, v);
            }
        }
        s
    }

    /// What VTank's option `name` is now, as VTank writes it (`meta_setting` takes it back): a
    /// distance in map units, a time in seconds, a switch false while the meta rests it. `None`
    /// for one that is no setting here.
    #[must_use]
    pub fn meta_setting_now(&self, name: &str) -> Option<Value> {
        use pyreal_automation::LootFrom;
        let map_units = |m: f32| {
            let u = f64::from(m) / files::usd::UNIT;
            let u = if u > 1.0 { f64::from(m) } else { u };
            Value::Num((u * 1e6).round() / 1e6)
        };
        let count = |n: u32| Value::Int(i64::from(n));
        #[allow(clippy::cast_possible_wrap)]
        let seconds = |d: std::time::Duration| Value::Int(d.as_secs() as i64);
        // A switch the meta turned off only rests.
        let works = |f| self.engine.is_on(f) && self.engine.resting(f).is_none();
        if let Some(f) = crate::calls::vtank_option(name) {
            if f == BotFeature::CombatRoute {
                return Some(self.navigation_on().into());
            }
            return Some(works(f).into());
        }
        let hunt = &self.where_to_hunt;
        let Some(s) = setting_of(name) else {
            return Some(match name.trim().to_ascii_lowercase().as_str() {
                "outdoorhuntradius" => count(hunt.radius),
                "outdoorhuntrange" => count(hunt.range),
                "outdoorhuntroam" => hunt.roam.into(),
                "outdoorhuntpick" => hunt.pick.word().into(),
                "huntonlogin" => hunt.on_login.into(),
                "patrolonlogin" => hunt.patrol_on_login.into(),
                _ => return None,
            });
        };
        let combat = self.combat.settings();
        let heal = &self.in_force.heal;
        Some(match s.target {
            Target::Combat(key) => match key {
                "range" => map_units(combat.range),
                "approach" => map_units(combat.approach),
                "height" => Value::Int(match combat.height {
                    Height::Low => 1,
                    Height::Medium => 2,
                    Height::High => 3,
                }),
                "summon" => combat.summon.into(),
                "pet_monsters" => count(combat.pet_monsters),
                "pet_range" if s.unit == Unit::Metres => map_units(combat.pet_range),
                "pet_range" => Value::Num(f64::from(combat.pet_range)),
                "pet_element" => combat.pet_element.map_or("any", DamageType::key).into(),
                "peace_when_idle" => combat.peace_when_idle.into(),
                "debuffs_only" => combat.debuffs_only.into(),
                "vulned_first" => combat.vulned_first.into(),
                _ => combat.power_auto.into(),
            },
            Target::Loot(key) => {
                let l = self.loot_now();
                match key {
                    "rynth_boost" => l.boost.into(),
                    "fellows" => (l.loot_from != LootFrom::MyKills).into(),
                    "all_corpses" => (l.loot_from == LootFrom::AllCorpses).into(),
                    "rynth_auto_stack" => l.auto_stack.into(),
                    "rynth_auto_cram" => l.auto_cram.into(),
                    "rynth_only_rare_corpses" => l.only_rare_corpses.into(),
                    "rynth_combine_salvage" => l.combine_salvage.into(),
                    "rynth_read_unknown_scrolls" => l.read_unknown_scrolls.into(),
                    _ => map_units(l.range_max_yards * 0.9144),
                }
            }
            Target::Heal(key) => match key {
                "cast_dispel_self" => heal.cast_dispel_self.into(),
                "use_dispel_items" => heal.use_dispel_items.into(),
                "health_below" => count(heal.health_below),
                "stamina_below" => count(heal.stamina_below),
                "mana_below" => count(
                    heal.mana_below
                        .or_else(|| heal.line(Vital::Mana, self.world.obs.character.as_deref()?))
                        .unwrap_or_default(),
                ),
                "health_idle_below" => count(heal.health_idle_below),
                "stamina_idle_below" => count(heal.stamina_idle_below),
                _ => count(heal.mana_idle_below),
            },
            Target::NavReach => map_units(self.hunt.settings().arrive),
            Target::Hunt("open_doors") => hunt.open_doors.into(),
            Target::Hunt(_) => hunt.boost_nav.into(),
            Target::Engine(_, "rebuff_minutes") => seconds(self.in_force.buff.rebuff_before),
            Target::Engine(..) => seconds(self.in_force.buff.idle_top_up),
            Target::IdleTopUp => (!self.in_force.buff.idle_top_up.is_zero()).into(),
            Target::MetaSwitch => self.meta_view().on.into(),
        })
    }

    /// Auto-Buff's settings as the character's file holds them (the idle top up to go back to).
    fn buff_settings_file(&self) -> pyreal_automation::BuffSettings {
        super::buff_settings(&self.doc.feature_text("auto-buff.toml")).0
    }

    /// `/vt nav load <name>`: the route file of that name in `Nav/`. With a meta on, the meta's
    /// route (Auto-Combat walks it while the meta keeps it); otherwise Where to Hunt's route, as
    /// the window chooses it. `resumed`: a meta's line said again only as automation starts again,
    /// so the meta's route goes on where it was.
    ///
    /// # Errors
    /// No route of that name, or it doesn't read.
    pub fn nav_load(&mut self, name: &str, resumed: bool) -> Result<String, String> {
        let names = self.route_names_now();
        // A route in a subfolder is found by its own name when only one subfolder has it
        // (RynthAi's NavFileList.Find).
        let file = match super::files::navs::find(&names, name) {
            super::files::navs::Found::One(f) => f,
            super::files::navs::Found::Many(same) => {
                return Err(format!(
                    "{} routes are named {name}: {}. Name the folder too, as in /vt nav load {}.",
                    same.len(),
                    same.join(", "),
                    super::route_edit::shown_name(&same[0])
                ))
            }
            super::files::navs::Found::None if names.is_empty() => {
                return Err(format!(
                    "No route called {name}. The RynthSuite Nav folder has no routes."
                ))
            }
            super::files::navs::Found::None => {
                return Err(format!(
                    "No route called {name}. Your routes: {}.",
                    names.join(", ")
                ))
            }
        };
        let Some(f) = &self.files else {
            return Err("Routes could not be loaded. The RynthSuite folder is missing.".into());
        };
        // A route loaded is a new route, even the one already walked: it starts where a new one
        // starts (RynthAi takes the loaded route as another).
        let route = hunt::load_route(&f.routes_dir(), &file)?;
        if self.engine.meta().is_some() {
            let shown = file.trim_end_matches(".nav").to_owned();
            if resumed {
                self.hunt.set_route(Some(route));
            } else {
                self.hunt.load_route(route);
            }
            self.engine.meta_route(&mut self.world, Some(&shown))?;
            return Ok(format!("The meta walks the route {shown}."));
        }
        let same = self.where_to_hunt.route.as_deref() == Some(file.as_str());
        let mut w = self.where_to_hunt.clone();
        w.route = Some(file.clone());
        self.set_where_to_hunt(w);
        if same {
            self.hunt.load_route(route);
        }
        Ok(format!("The hunt's route is {file}."))
    }

    /// `/vt loot load <name>`: Auto-Loot's profile, the `.utl` file of that name in `loot/`, read
    /// on the next frame.
    ///
    /// # Errors
    /// No profile of that name, or the world doesn't allow Auto-Loot.
    pub fn loot_load(&mut self, name: &str) -> Result<String, String> {
        let names = self.loot_profiles();
        let Some(file) = file_named(&names, name, "utl") else {
            return Err(if names.is_empty() {
                format!("No loot profile called {name}: the RynthSuite Loot folder has none.")
            } else {
                format!(
                    "No loot profile called {name}. Your loot profiles: {}.",
                    names.join(", ")
                )
            });
        };
        if let Some(why) = self.refusal(BotFeature::Loot) {
            return Err(why);
        }
        self.loot_load_later = Some(file.clone());
        Ok(format!("Auto-Loot loots by {file}."))
    }

    /// `/vt forcebuff` (`on`) and `/vt cancelforcebuff` or `/vt cancelbuff`.
    ///
    /// # Errors
    /// Auto-Buff did not take it.
    pub fn force_buff(&mut self, on: bool) -> Result<String, String> {
        self.engine.set_option(
            BotFeature::SelfBuff,
            "rebuff",
            if on { "force" } else { "cancel" },
        )?;
        // Auto-Buff itself says in the chat that it starts or is canceled.
        Ok(if on && !self.engine.is_on(BotFeature::SelfBuff) {
            "Auto-Buff casts every buff again once it is switched on (it is off now).".to_owned()
        } else {
            String::new()
        })
    }

    /// `/ra buff skipped`: the character is read for it, and the lines said from the next
    /// frame on.
    fn ask_left_out(&mut self) {
        self.left_out_asked = true;
        self.need_asked
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Say the buffs left out, once the character has been read.
    pub(super) fn say_left_out(&mut self) {
        if !self.left_out_asked {
            return;
        }
        let Some((_, c)) = &self.built else {
            return;
        };
        let lines = pyreal_automation::buff::left_out(c, &self.in_force.buff);
        self.left_out_asked = false;
        for line in lines {
            self.tell(line);
        }
    }

    /// `/vt setattackbar <0 to 1>`: Auto-Combat's power, set (not automatic).
    ///
    /// # Errors
    /// Never as yet; the bar is clamped.
    pub fn attack_bar(&mut self, bar: f64) -> Result<String, String> {
        let pct = if bar > 1.0 { bar } else { bar * 100.0 };
        let mut c = self.combat.settings();
        c.power = u8::try_from(pyreal_primitives::num::to_i64_f64(
            pct.round().clamp(0.0, 100.0),
        ))
        .unwrap_or(100);
        c.power_auto = false;
        let p = c.power;
        self.combat.set_settings(c);
        Ok(format!("Auto-Combat attacks at {p} percent power."))
    }

    /// A meta's NeedToBuff: Auto-Buff's own reading while it works, otherwise whether one of the
    /// character's own buffs is due by Auto-Buff's settings (a meta rests Auto-Buff to ask this).
    #[must_use]
    pub fn need_to_buff(&self) -> bool {
        let f = BotFeature::SelfBuff;
        if self.engine.is_on(f) && self.engine.resting(f).is_none() {
            return self.buff_need.due();
        }
        // The character is read from the next frame on, while nothing is switched on too.
        self.need_asked
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.built.as_ref().is_some_and(|(_, c)| {
            pyreal_automation::buff::needs_buffing(c, &self.in_force.buff, self.clock.now())
        })
    }

    /// The priority Auto-Combat's monster rules give the monster `m` (-1: left alone).
    #[must_use]
    pub fn monster_priority(&self, m: &pyreal_automation::Monster) -> i32 {
        self.combat.rule_of(m).priority
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_automation::{FakeClock, WallTime};

    #[test]
    fn vtank_values_read_in_pyreals_units() {
        assert_eq!(read_value("a", Unit::Metres, ".018"), Ok("4.32".into()));
        assert_eq!(read_value("a", Unit::Metres, "25"), Ok("25".into()));
        assert_eq!(read_value("a", Unit::Bool, "True"), Ok("yes".into()));
        assert_eq!(read_value("a", Unit::Bool, "off"), Ok("no".into()));
        assert_eq!(read_value("a", Unit::Bool, "0"), Ok("no".into()));
        assert!(read_value("a", Unit::Bool, "maybe").is_err());
        assert_eq!(read_value("a", Unit::Percent, "30"), Ok("30".into()));
        assert_eq!(read_value("a", Unit::Percent, "0.5"), Ok("50".into()));
        assert_eq!(read_value("a", Unit::Minutes, "5400"), Ok("90".into()));
        assert_eq!(read_value("a", Unit::Height, "1"), Ok("low".into()));
        assert_eq!(read_value("a", Unit::Height, "2"), Ok("medium".into()));
        assert_eq!(read_value("a", Unit::Height, "3"), Ok("high".into()));
        assert_eq!(read_value("a", Unit::Height, "0"), Ok("low".into()));
        assert!(read_value("a", Unit::Metres, "far").is_err());
    }

    #[test]
    fn every_option_a_meta_sets_reads_back_as_it_was_set() {
        let clock = FakeClock::new(WallTime {
            unix_ms: 1_796_040_000_000,
            utc_offset_secs: 0,
        });
        let log = pyreal_automation::Log::in_memory();
        let mut n = Native::with(std::sync::Arc::new(clock), log, "Alba", None);
        let was: Vec<_> = SETTINGS
            .iter()
            .map(|s| n.meta_setting_now(s.name).expect(s.name))
            .collect();
        let of = |v: &Value| crate::calls::value_text(Some(v));
        // The switch needs a meta, and the last of a pair on one setting decides it.
        for s in SETTINGS.iter().filter(|s| s.name != "enablemeta") {
            for v in ["0.1", "0.05", "true", "false", "3", "Fire", "45", "600"] {
                if n.meta_setting(s.name, v).is_err() {
                    continue;
                }
                let now = of(&n.meta_setting_now(s.name).expect(s.name));
                n.meta_setting(s.name, &now).expect(s.name);
                let again = of(&n.meta_setting_now(s.name).expect(s.name));
                assert_eq!(again, now, "{} set to {v}", s.name);
            }
        }
        n.meta_setting("AttackDistance", "0.1").unwrap();
        assert_eq!(n.meta_setting_now("AttackDistance"), Some(Value::Num(0.1)));
        n.meta_setting("NavCloseStopRange", "0.01").unwrap();
        n.meta_setting("OpenDoors", "False").unwrap();
        assert_eq!(
            n.meta_setting_now("NavCloseStopRange"),
            Some(Value::Num(0.01))
        );
        assert!((n.hunt.settings().arrive - 2.4).abs() < 1e-3);
        assert_eq!(n.meta_setting_now("opendoors"), Some(false.into()));
        n.meta_setting("CombineSalvage", "False").unwrap();
        assert_eq!(n.meta_setting_now("CombineSalvage"), Some(false.into()));
        n.meta_setting("RebuffTimeRemainingSeconds", "600").unwrap();
        assert_eq!(
            n.run_bot_line("/vt opt get RebuffTimeRemainingSeconds"),
            "RebuffTimeRemainingSeconds is 600."
        );
        // The looter's Loot Only Rare Corpses, not its Loot Mode.
        n.meta_setting("LootOnlyRareCorpses", "True").unwrap();
        assert!(n.loot_now().only_rare_corpses);
        assert!(!n.loot_now().rares_mode);
        for (one, other) in [
            ("DebuffsOnly", "VulnedFirst"),
            ("VulnedFirst", "DebuffsOnly"),
        ] {
            n.meta_setting(one, "True").unwrap();
            n.meta_setting(other, "False").unwrap();
            assert_eq!(n.meta_setting_now(one), Some(true.into()));
            assert_eq!(n.meta_setting_now(other), Some(false.into()));
        }
        // A change the player makes afterward is what is read.
        n.set_rynth_loot("rynth_combine_salvage", true.into())
            .unwrap();
        assert_eq!(n.meta_setting_now("CombineSalvage"), Some(true.into()));
        // What was read before puts everything back.
        for (s, v) in SETTINGS
            .iter()
            .zip(&was)
            .filter(|(s, _)| s.name != "enablemeta")
        {
            n.meta_setting(s.name, &of(v)).expect(s.name);
        }
        for (s, v) in SETTINGS.iter().zip(&was) {
            assert_eq!(n.meta_setting_now(s.name).as_ref(), Some(v), "{}", s.name);
        }
        assert_eq!(n.meta_setting_now("DoorOpenRange"), None);
    }

    #[test]
    fn every_option_the_metas_set_is_a_setting_a_switch_or_says_why_not() {
        for name in [
            "AttackDistance",
            "ApproachDistance",
            "CastDispelSelf",
            "UseDispelItems",
            "SummonPets",
            "LootPriorityBoost",
            "NavCloseStopRange",
            "DebuffsOnly",
            "VulnedFirst",
            "AutoStack",
            "AutoCram",
            "LootOnlyRareCorpses",
        ] {
            assert!(setting_of(name).is_some(), "{name}");
            assert_eq!(unavailable(name), None, "{name}");
        }
        assert_eq!(unavailable("EnableCombat"), None);
        assert_eq!(unavailable("OpenDoors"), None);
        let why = unavailable("DoorOpenRange").expect("not here");
        assert_eq!(
            why,
            "DoorOpenRange is not available here: the door range is Door Detection Range in RynthSuite Settings."
        );
        let why = unavailable("SwitchWandsToDebuff").expect("a VTank option");
        assert!(
            why.starts_with("SwitchWandsToDebuff is not available here"),
            "{why}"
        );
        // A name VTank never had is no option at all (its own sentence elsewhere).
        assert_eq!(unavailable("EnabeLooting"), None);
        assert!(nothing_to_do("vtank.PatchExpressionEngine"));
    }

    #[test]
    fn a_route_or_profile_is_found_by_its_name_in_any_case_with_or_without_its_extension() {
        let names = vec!["LifestoneRecall.nav".to_owned(), "Hunt.nav".to_owned()];
        assert_eq!(
            file_named(&names, "lifestonerecall", "nav"),
            Some("LifestoneRecall.nav".into())
        );
        assert_eq!(
            file_named(&names, "Hunt.nav", "nav"),
            Some("Hunt.nav".into())
        );
        assert_eq!(file_named(&names, "Nowhere", "nav"), None);
    }
}
