//! The bots' command words the player types: VTank's `/vt`, RynthAi's `/ra`, Mag-Tools' `/mt` and
//! UtilityBelt's `/ub`, read into what the client's own automation does for them. A plugin that
//! claims one of the verbs answers it instead.

use pyreal_plugin_api::BotFeature;

use crate::automation::auto_vendor::{self, VendorWord};
use crate::automation::metawords;
use crate::automation::ra_words::{switch_of, Switch, SwitchTo};

/// The verbs, as [`crate::calls::BOT_VERBS`] names them.
pub use crate::calls::BOT_VERBS;

/// What a command word asks of the automation.
#[derive(Debug, Clone, PartialEq)]
pub enum Word {
    /// Carry on after a stop or a pause.
    Start,
    /// Stop until started again; what is switched on stays on.
    Stop,
    /// Pause for this many seconds.
    Pause(u32),
    /// Everything off and peace.
    Panic,
    /// A VTank option set: the feature it switches and how.
    Set(BotFeature, bool),
    /// A VTank option read.
    Get(BotFeature),
    /// RynthAi's `/ra follow`, and UtilityBelt's `/ub follow` and `/ub followp`.
    Follow(crate::automation::following::FollowAsk),
    /// `/vt meta load <name>`: choose the meta from the metas folder and turn it on.
    MetaLoad(String),
    /// `/vt setmetastate <state>`.
    MetaState(String),
    /// `/ra hunt fence ...` or `/vt opt set <hunt option> <value>`: one of the hunt's options
    /// (see [`crate::automation::hunt::OPTIONS`]), by its name, and the value.
    Hunt(String, String),
    /// `/vt nav load <name>`: a route file in the server's `Nav/` folder.
    NavLoad(String),
    /// `/vt loot load <name>` (`lootprofile`, `looting`): a loot profile in `loot/`.
    LootLoad(String),
    /// `/vt forcebuff` (true), `/vt cancelforcebuff` and `/vt cancelbuff` (false).
    ForceBuff(bool),
    /// `/ra buff skipped`: the buffs left out because the character can't use them.
    BuffsLeftOut,
    /// `/vt setattackbar <0 to 1>`.
    AttackBar(f64),
    /// `/vt opt set <option> <value>` for one of VTank's options that sets one of Pyreal's
    /// settings (see [`crate::automation::metawords::SETTINGS`]): its name and the value as given.
    Setting(String, String),
    /// `/vt opt get <option>` for one of those.
    GetSetting(String),
    /// `/ub autovendor` and `/ub vendor`.
    Vendor(VendorWord),
    /// `/ub opt set` (with a value) or `get` of an AutoVendor option, by its setting.
    VendorOption(&'static str, Option<String>),
    /// One of [`RUNNERS`] or a use word, which the client's meta runner answers for a meta's lines, a
    /// route's and the player's: the line.
    MetaLine(String),
    /// A word a window answers (`/ra find`, `/ra xp`): the line, for the interface.
    Window(String),
    /// `/ra help`: the words answered.
    Help,
    /// `/vt reverseroute`: the route the other way round, or `true` reversed and `false` its own
    /// way.
    ReverseRoute(Option<bool>),
    /// `/vt reverseroutequery`: which way round it is.
    RouteWay,
    /// `/ra navprio`, `lootprio` and `navlootprio`: Boost Nav Priority, Boost Loot Priority or
    /// both, on, off or the other way.
    Boost {
        nav: bool,
        loot: bool,
        on: Option<bool>,
    },
    /// Taken with nothing to do; the sentence says why.
    Noted(String),
    /// RynthAi's looting words, which the Rynth looter answers.
    Loot(LootWord),
    /// `/ra scribe ...`: level VIII scroll crafting.
    Scribe(ScribeWord),
    /// `/ub autotrade` and `/ra autotrade` with what follows them, and `/ub opt set` or `get` of
    /// an `AutoTrade.` option as `opt ...`: read by [`crate::automation::autotrade`].
    AutoTrade(String),
    /// RynthAi's `/ra dunnav-explore` with what follows it (`explore`), or `/ra dunnav-patrol`.
    DunNav { explore: bool, args: Vec<String> },
    /// RynthAi's `/ra hunt` with what follows it, but the fence ([`Word::Hunt`]): read by
    /// [`crate::automation::hunt_words`].
    HuntWord(Vec<String>),
    /// RynthAi's `/ra dunhunt` with what follows it: read by
    /// [`crate::automation::dun_hunt`].
    DunHunt(Vec<String>),
    /// RynthAi's `/ra camp` with what follows it: read by `crate::automation::camp`.
    Camp(Vec<String>),
    /// RynthAi's `/ra hazard` with what follows it: read by
    /// [`crate::automation::hazard_words`].
    Hazard(Vec<String>),
    /// RynthAi's `/ra dunroute` with what follows it, or `/ra dunpatrol-save` (`patrol_save`):
    /// read by [`crate::automation::dun_routes`].
    DunRoute {
        patrol_save: bool,
        args: Vec<String>,
    },
    /// RynthAi's `/ra dunnav-to` with what follows it, or its `/ra dunnav` (`coords`).
    DunNavTo { coords: bool, args: Vec<String> },
    /// RynthAi's `/ra nav`, `/ra navtrail` and `/ra navrec` (`verb`) with what follows them:
    /// read by [`crate::automation::navwords`].
    Nav { verb: String, args: Vec<String> },
    /// RynthAi's `/ra norecharge` (`rechargehold`): Disable recharging, for health, stamina and
    /// mana in that order where each is true. `on` is none for a toggle.
    NoRecharge { vitals: [bool; 3], on: Option<bool> },
    /// RynthAi's `/ra petelement`, the element combat pets are summoned for. `None` reads it and
    /// what each listed essence deals. Else it is the word typed (`any`, or a damage type).
    PetElement(Option<String>),
    /// RynthAi's `/ra ammo` with the words after it, for missile ammunition crafting, Make ammo now
    /// and Make ammo when low.
    Ammo(Vec<String>),
    /// RynthAi's `/ra pets [show|hide|toggle]`: the Items window at its Pets section.
    PetsWindow(String),
    /// RynthAi's `/ra metamgr` with the words after it, which the Meta Manager in
    /// [`crate::automation::meta_schedule`] reads.
    MetaMgr(Vec<String>),
    /// RynthAi's `/ra timed` with the words after it: Timed Commands
    /// ([`crate::automation::timed`]).
    Timed(Vec<String>),
    /// RynthAi's `/ra gear` with the words after it: Active Gear
    /// ([`crate::automation::active_gear`]).
    Gear(Vec<String>),
    /// RynthAi's `/ra tradeshop` with the words after it: the Trade Shop
    /// ([`crate::automation::trade_shop`]).
    TradeShop(Vec<String>),
    /// RynthAi's `/ra kits` with the words after it: Make kits and Make kits when low.
    Kits(Vec<String>),
    /// RynthAi's `/ra autoconfirm` with the words after it: Auto-confirm crafting.
    AutoConfirm(Vec<String>),
    /// RynthAi's `/ra healothers`: Heal Others on, off, toggled (none) or its status.
    HealOthers(Option<HealOthersWord>),
    /// RynthAi's words for a setting that is on or off (`/ra fightselected`).
    Switch(Switch, SwitchTo),
    /// RynthAi's `/ra meleelow`, `meleemid` and `meleehigh`: `low`, `medium` or `high`.
    MeleeHeight(&'static str),
    /// RynthAi's `/ra power`: automatic or a percentage, or nothing to read it.
    Power(Option<Option<u8>>),
    /// RynthAi's `/ra buffprofile` with a name, or nothing or `list` for the names.
    BuffProfile(String),
    /// RynthAi's `/ra settings` with the words after it: the settings profiles.
    Profile(Vec<String>),
    /// RynthAi's `/ra meta list`.
    MetaList,
    /// `/ra tinker` with the words after it: the Crafting window's tinkering calculator.
    Tinker(Vec<String>),
    /// A word Auto-Heal answers by its own setting `key` with `value`, saying later what came of
    /// it: RynthAi's `/ra recharge` and its one-touch `/ra heal`, `/ra stam` and `/ra mana`.
    Vitals {
        key: &'static str,
        value: &'static str,
    },
    /// `/rsort` with the words after it, and UtilityBelt's `/ub packsort` words: RynthSort
    /// ([`crate::automation::rynth_sort`]).
    RynthSort(String),
    /// `/ro` with the words after it: RynthOracle's windows answer it.
    RynthOracle(String),
    /// `/rv` with the words after it: RynthVision's window answers it.
    RynthVision(String),
}

/// What `/ra healothers` asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealOthersWord {
    On,
    Off,
    Status,
}

/// How `/ra healothers` is typed.
pub const HEAL_OTHERS_USAGE: &str = "/ra healothers [on|off|status]";

/// How `/ra norecharge` is typed.
pub const NO_RECHARGE_USAGE: &str = "/ra norecharge [hp|stam|mana|all] [on|off]";

/// `/ra norecharge` and what follows it.
fn no_recharge(words: &[String]) -> Result<Word, String> {
    let w = |i: usize| {
        words
            .get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let (mut which, mut on_off) = (w(1), w(2));
    // "/ra norecharge on" and "off" are for all three.
    if matches!(which.as_str(), "on" | "off" | "1" | "0" | "true" | "false") {
        on_off = std::mem::replace(&mut which, "all".to_owned());
    }
    let vitals = match which.as_str() {
        "" | "all" => [true; 3],
        "hp" | "health" | "heal" => [true, false, false],
        "st" | "stam" | "stamina" => [false, true, false],
        "mn" | "mana" => [false, false, true],
        _ => {
            return Err(format!(
                "{NO_RECHARGE_USAGE}. No recharge has no vital called {which}."
            ))
        }
    };
    let on = match on_off.as_str() {
        "" | "toggle" => None,
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => {
            return Err(format!(
                "{NO_RECHARGE_USAGE}. No recharge can't be set to {on_off}."
            ))
        }
    };
    Ok(Word::NoRecharge { vitals, on })
}

/// A word of level VIII scroll crafting (the scroll-scribe script's window and commands).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScribeWord {
    /// `/ra scribe`: what can be made and read, and what is running.
    Status,
    /// `/ra scribe list [part of a name]`: what can be made.
    List(String),
    /// `/ra scribe scrolls`: the scrolls carried.
    Scrolls,
    /// `/ra scribe missing [part of a name]`.
    Missing(String),
    /// `/ra scribe carry`: the pieces carried.
    Carry,
    /// `/ra scribe make <name>`.
    Make(String),
    /// `/ra scribe make all`: one of each spell not known; asks first.
    MakeAll,
    /// `/ra scribe read <name>`.
    Read(String),
    /// `/ra scribe read all`: every carried scroll whose spell is not known.
    ReadAll,
    /// `/ra scribe yes` and `no`: the answer to [`Self::MakeAll`].
    Confirm(bool),
    /// `/ra scribe stop`: after the step that is running.
    Stop,
    /// `/ra scribe readafter on|off`.
    ReadAfter(bool),
    /// `/ra scribe hideknown on|off`.
    HideKnown(bool),
}

fn scribe_word(words: &[String]) -> Result<ScribeWord, String> {
    const USAGE: &str = "/ra scribe, then list, scrolls, missing, carry, make <name>, make all, read <name>, read all, stop, readafter on|off or hideknown on|off.";
    let w = |i: usize| {
        words
            .get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let rest = || words.get(2..).map(|r| r.join(" ")).unwrap_or_default();
    let onoff = || match w(2).as_str() {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(USAGE.to_owned()),
    };
    Ok(match (w(1).as_str(), w(2).as_str()) {
        ("" | "status", _) => ScribeWord::Status,
        ("list", _) => ScribeWord::List(rest()),
        ("scrolls", _) => ScribeWord::Scrolls,
        ("missing", _) => ScribeWord::Missing(rest()),
        ("carry", _) => ScribeWord::Carry,
        ("make", "all") if words.len() == 3 => ScribeWord::MakeAll,
        ("make", n) if !n.is_empty() => ScribeWord::Make(rest()),
        ("read", "all") if words.len() == 3 => ScribeWord::ReadAll,
        ("read", n) if !n.is_empty() => ScribeWord::Read(rest()),
        ("yes", _) => ScribeWord::Confirm(true),
        ("no" | "cancel", _) => ScribeWord::Confirm(false),
        ("stop", _) => ScribeWord::Stop,
        ("readafter", _) => ScribeWord::ReadAfter(onoff()?),
        ("hideknown", _) => ScribeWord::HideKnown(onoff()?),
        _ => return Err(USAGE.to_owned()),
    })
}

/// One of RynthAi's looting words.
#[derive(Debug, Clone, PartialEq)]
pub enum LootWord {
    /// `/ra loot why`: about the selected item.
    Why,
    /// A setting of the Rynth looter: its key and the value.
    Set(&'static str, String),
    /// `/ra lootname add <name>`, and `remove` (`false`).
    Name(String, bool),
    /// `/ra lootname list`.
    Names,
    /// `/ra itemtool chest set` (the selected object is the chest) and `key`.
    PickChest,
    PickKey,
    /// `/ra itemtool chest start` (`true`) and `stop`.
    ChestRun(bool),
    /// A pass done now: its command key.
    Now(&'static str),
    /// `/ub autosalvage` lists what carried items would be salvaged, and `force` (`true`)
    /// salvages them.
    SalvageCarried(bool),
    /// `/ra salvstate`.
    SalvageState,
    /// `/ub opt get AutoSalvage.OnlyFromMainPack`.
    SalvageMainOnly,
    /// `/ra loot today`: Keep # per day's counts; with `clear`, a rule's name or none for all.
    Today(Option<Option<String>>),
}

/// The words answered typed, as `/ra help` lists them, a line for each kind.
const ANSWERED: &str = "Automation: /vt and /ra start, stop and pause, /ra panic, /ra why, /ra help, /ra timed, /ra settings, /ra clearbusy, /ra quit, /vt opt set and get.\nCombat and buffs: /ra combat, /ra fightselected, /ra debuffall, /ra meleewalls, /ra dfheight, /ra power, /ra meleelow, /ra meleemid, /ra meleehigh, /vt setattackbar, /ra petelement, /ra pets, /ra ammo, /ra forcebuff, /ra cancelforcebuff, /ra buff skipped, /ra buffprofile, /ra buffitems, /ra buffwanddefense, /ra recharge, /ra norecharge, /ra heal, /ra stam, /ra mana, /ra healothers.\nNavigation: /ra follow, /ub follow, /ra hunt, /vt nav load, /vt reverseroute, /ra nav, /ra navtrail, /ra navrec, /ra addnavpt, /ra owncorpse, /ra dunnav-explore, /ra dunnav-patrol, /ra dunnav, /ra dunnav-to, /ra dunhunt, /ra camp, /ra dunroute, /ra dunpatrol-save, /ra hazard, /ra navprio, /ub portal.\nItems: /vt loot load, /ra loot, /ra lootcheck, /ra lootname, /ra chests, /ra groundloot, /ra itemtool, /ra aetheria, /ra autocram, /ra autostack, /ra autosalvage, /ub autosalvage, /ra salvstate, /ra kits, /ra tinker, /ra autoconfirm, /ra scribe, /ub autovendor, /ub vendor, /ra tradeshop, /ra autotrade, /ub autotrade, /ub give, /ub count, /rsort, /ub packsort.\nMetas: /ra meta load, /ra setmetastate, /ra metamgr, /ra mexec, /ub delay, /ub prepclick.\nWindows and lists: /ro, /rv, /ra find, /ra ginv, /ra translate, /ra mobwhere, /ra xp, /ra fellow, /ra gear, /ra myquests, /ra spells, /ra quests, /ra buttons, /ra miniremote, /ra itemhud, /ra daynight, /ra bar.\nUse /ra, /mt or /ub followed by use, select, cast, face, jump, loot, drop or give and a name.";

/// What `/ra help` says.
#[must_use]
pub const fn help() -> &'static str {
    ANSWERED
}

/// RynthAi's pause with no time, and its limits.
pub const PAUSE_SECS: u32 = 60;
pub const PAUSE_MAX_SECS: u32 = 3600;

/// The command `verb` (one of [`BOT_VERBS`], lower case) with `words` after it: what it asks, or
/// what to tell the player when it isn't one the client answers.
///
/// # Errors
/// The sentence for the player: the word isn't answered here, or its option is unknown.
pub fn read(verb: &str, words: &[String]) -> Result<Word, String> {
    let w = |i: usize| {
        words
            .get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    if verb == "ro" {
        return Ok(Word::RynthOracle(words.join(" ")));
    }
    if verb == "rv" {
        return Ok(Word::RynthVision(words.join(" ")));
    }
    if verb == "rsort" {
        return Ok(Word::RynthSort(words.join(" ")));
    }
    let first = w(0);
    match (verb, first.as_str()) {
        ("vt" | "ra", "start" | "resume") => Ok(Word::Start),
        ("vt" | "ra", "stop") => Ok(Word::Stop),
        ("vt" | "ra", "pause") => {
            let secs = match words.get(1) {
                None => PAUSE_SECS,
                Some(s) => s
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| {
                        u32::try_from(pyreal_primitives::num::to_i64_f64(
                            x.round().clamp(1.0, 3600.0),
                        ))
                        .unwrap_or(PAUSE_SECS)
                    })
                    .ok_or_else(|| format!("/{verb} pause takes a number of seconds."))?,
            };
            Ok(Word::Pause(secs.clamp(1, PAUSE_MAX_SECS)))
        }
        ("ra", "panic") => Ok(Word::Panic),
        ("ub" | "ra", "autotrade") => Ok(Word::AutoTrade(
            words.get(1..).map(|w| w.join(" ")).unwrap_or_default(),
        )),
        ("vt" | "mt" | "ub", "opt") if crate::automation::autotrade::is_option(&w(2)) => {
            match w(1).as_str() {
                "get" | "set" => Ok(Word::AutoTrade(words.join(" "))),
                _ => Err(format!("/{verb} opt set {} true or false.", words[2])),
            }
        }
        ("ub" | "ra", "autosalvage") => match w(1).as_str() {
            "" => Ok(Word::Loot(LootWord::SalvageCarried(false))),
            "force" if words.len() == 2 => Ok(Word::Loot(LootWord::SalvageCarried(true))),
            _ => Err(format!(
                "/{verb} autosalvage lists, and /{verb} autosalvage force salvages."
            )),
        },
        ("ra", "salvstate") => Ok(Word::Loot(LootWord::SalvageState)),
        ("ub", "opt") if w(2) == "autosalvage.onlyfrommainpack" => {
            let set = |v: &str| {
                Ok(Word::Loot(LootWord::Set(
                    "rynth_salvage_main_only",
                    v.to_owned(),
                )))
            };
            match (w(1).as_str(), w(3).as_str()) {
                ("get", _) => Ok(Word::Loot(LootWord::SalvageMainOnly)),
                ("set", "true" | "on" | "yes" | "1") => set("yes"),
                ("set", "false" | "off" | "no" | "0") => set("no"),
                _ => Err("/ub opt set AutoSalvage.OnlyFromMainPack true or false.".to_owned()),
            }
        }
        ("ra", "meta") if w(1) == "list" => Ok(Word::MetaList),
        ("vt" | "ra", "meta") if w(1) == "load" => {
            let name = words.get(2..).map(|w| w.join(" ")).unwrap_or_default();
            if name.trim().is_empty() {
                return Err(format!(
                    "/{verb} meta load takes the name of a meta in your metas folder."
                ));
            }
            Ok(Word::MetaLoad(name))
        }
        ("ra", "meta") => Err("/ra meta takes load followed by a name, or list.".to_owned()),
        ("vt" | "ra", "setmetastate") | ("ra", "metastate") => {
            let state = words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
            if state.trim().is_empty() {
                return Err(format!("/{verb} setmetastate takes the name of a state."));
            }
            Ok(Word::MetaState(state))
        }
        // Anything else after /ra loot is the item to take from what is open.
        ("ra", "loot") if !["", "why", "today", "mode"].contains(&w(1).as_str()) => {
            Ok(Word::MetaLine(format!("/ra {}", words.join(" "))))
        }
        (
            "ra",
            "loot" | "lootname" | "groundloot" | "itemtool" | "aetheria" | "autocram" | "autostack",
        ) => loot_word(words).map(Word::Loot),
        ("ra", "scribe") => scribe_word(words).map(Word::Scribe),
        ("ra", "dunnav-explore") => Ok(Word::DunNav {
            explore: true,
            args: words.get(1..).unwrap_or_default().to_vec(),
        }),
        ("ra", "dunnav-patrol") => Ok(Word::DunNav {
            explore: false,
            args: Vec::new(),
        }),
        ("ra", "dunhunt") => Ok(Word::DunHunt(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "camp") => Ok(Word::Camp(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "hazard") => Ok(Word::Hazard(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "dunroute" | "dunpatrol-save") => Ok(Word::DunRoute {
            patrol_save: w(0) == "dunpatrol-save",
            args: words.get(1..).unwrap_or_default().to_vec(),
        }),
        ("ra", "dunnav-to" | "dunnav") => Ok(Word::DunNavTo {
            coords: w(0) == "dunnav",
            args: words.get(1..).unwrap_or_default().to_vec(),
        }),
        ("ra", "nav") if w(1) == "load" => {
            named(words, "/ra nav load takes the name of a route.").map(Word::NavLoad)
        }
        ("ra", "nav" | "navtrail" | "navrec" | "addnavpt" | "navaddpt") => Ok(Word::Nav {
            verb: if first == "navaddpt" {
                "addnavpt".to_owned()
            } else {
                w(0)
            },
            args: words.get(1..).unwrap_or_default().to_vec(),
        }),
        ("ra", "follow") | ("ub", "follow" | "followp") => Ok(Word::Follow(
            crate::automation::following::FollowAsk::read(words.get(1..).unwrap_or_default()),
        )),
        ("ra", "buff") => match w(1).as_str() {
            "skipped" => Ok(Word::BuffsLeftOut),
            "force" => Ok(Word::ForceBuff(true)),
            "cancel" => Ok(Word::ForceBuff(false)),
            _ => Err("/ra buff takes force, cancel or skipped.".to_owned()),
        },
        ("ra", "norecharge" | "rechargehold") => no_recharge(words),
        ("ra", "ammo") => Ok(Word::Ammo(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "metamgr") => Ok(Word::MetaMgr(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "timed") => Ok(Word::Timed(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "gear") => Ok(Word::Gear(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "tradeshop") => Ok(Word::TradeShop(words.get(1..).unwrap_or_default().to_vec())),
        // The chat box answers it itself as it is typed; one sent from elsewhere comes here.
        ("ra", "help" | "?") => Ok(Word::Help),
        ("ra", "find" | "ginv" | "translate" | "mobwhere" | "xp" | "why") | ("ub", "xp") => {
            Ok(Word::Window(format!("/{verb} {}", words.join(" "))))
        }
        ("ra", "xpreport") => Ok(Word::Window(line_as("/ra xp", words))),
        ("ra", "tr") => Ok(Word::Window(line_as("/ra translate", words))),
        ("ra", f) if WINDOW_WORDS.contains(&f) => {
            Ok(Word::Window(format!("/ra {}", words.join(" "))))
        }
        // These open the window their settings are in.
        ("ra", "dfheight") if ["window", "show"].contains(&w(1).as_str()) => {
            Ok(Word::Window("/ra dfheight show".to_owned()))
        }
        ("ra", "buffitems") if ["open", "panel", "window"].contains(&w(1).as_str()) => {
            Ok(Word::Window("/ra buffitems show".to_owned()))
        }
        ("ra", "lootcheck" | "testitem") if words.len() == 1 => Ok(Word::Loot(LootWord::Why)),
        ("ra", "lootcheck" | "testitem") => Err(
            "/ra lootcheck is about the item you have selected, and takes nothing after it.".into(),
        ),
        ("ra", "forcebuff") => Ok(Word::ForceBuff(true)),
        ("ra", "cancelforcebuff") => Ok(Word::ForceBuff(false)),
        ("ra", "meleelow") => Ok(Word::MeleeHeight("low")),
        ("ra", "meleemid" | "meleemedium") => Ok(Word::MeleeHeight("medium")),
        ("ra", "meleehigh") => Ok(Word::MeleeHeight("high")),
        ("ra", "power") => match w(1).as_str() {
            "" => Ok(Word::Power(None)),
            "auto" => Ok(Word::Power(Some(None))),
            p => p
                .parse::<u8>()
                .ok()
                .filter(|p| *p <= 100)
                .map(|p| Word::Power(Some(Some(p))))
                .ok_or_else(|| "/ra power takes 0 to 100, or auto.".to_owned()),
        },
        ("ra", "buffprofile") => Ok(Word::BuffProfile(
            words.get(1..).map(|w| w.join(" ")).unwrap_or_default(),
        )),
        ("ra", "settings") => Ok(Word::Profile(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "myquests" | "refreshquests") => Ok(Word::MetaLine("/ub myquests".to_owned())),
        ("ra", "quit" | "exit") => Ok(Word::MetaLine("/mt quit".to_owned())),
        ("ra", "mexec") => Ok(Word::MetaLine(line_as("/ub mexec", words))),
        ("ra", "fellowship") => Ok(Word::MetaLine(line_as("/ra fellow", words))),
        ("ra", "fellowinfo") => Ok(Word::MetaLine("/ra fellow status".to_owned())),
        ("ra", f) if switch_of(f).is_some() => switch_word(f, &w(1)),
        ("ra", w0 @ ("navprio" | "lootprio" | "navlootprio")) => Ok(Word::Boost {
            nav: w0 != "lootprio",
            loot: w0 != "navprio",
            on: match w(1).as_str() {
                "on" | "1" | "true" => Some(true),
                "off" | "0" | "false" => Some(false),
                _ => None,
            },
        }),
        ("ra", "kits") => Ok(Word::Kits(words.get(1..).unwrap_or_default().to_vec())),
        // RynthAi's `/ra combat on|off`, the Combat switch; alone it says how it stands.
        ("ra", "combat") => match w(1).as_str() {
            "" => Ok(Word::Get(BotFeature::Combat)),
            "on" | "1" | "true" => Ok(Word::Set(BotFeature::Combat, true)),
            "off" | "0" | "false" => Ok(Word::Set(BotFeature::Combat, false)),
            _ => Err("Usage: /ra combat on|off".to_owned()),
        },
        ("ra", "healothers" | "healother") => match w(1).as_str() {
            "" | "toggle" => Ok(Word::HealOthers(None)),
            "on" | "1" | "true" => Ok(Word::HealOthers(Some(HealOthersWord::On))),
            "off" | "0" | "false" => Ok(Word::HealOthers(Some(HealOthersWord::Off))),
            "status" | "list" | "?" => Ok(Word::HealOthers(Some(HealOthersWord::Status))),
            _ => Err(format!("Usage: {HEAL_OTHERS_USAGE}")),
        },
        ("ra", "tinker") => Ok(Word::Tinker(words.get(1..).unwrap_or_default().to_vec())),
        ("ra", "autoconfirm") => Ok(Word::AutoConfirm(
            words.get(1..).unwrap_or_default().to_vec(),
        )),
        ("ra", "petelement") => Ok(Word::PetElement(
            Some(w(1)).filter(|a| !a.is_empty() && a != "status"),
        )),
        ("ra", "pets" | "pet") => match w(1).as_str() {
            "" => Ok(Word::PetsWindow("toggle".to_owned())),
            a @ ("show" | "hide" | "toggle") => Ok(Word::PetsWindow(a.to_owned())),
            _ => Err("/ra pets takes show, hide or toggle.".to_owned()),
        },
        ("ra", "recharge") => Ok(Word::Vitals {
            key: "recharge_now",
            value: "",
        }),
        ("ra", "heal" | "healme" | "onetouchheal") => Ok(Word::Vitals {
            key: "one_touch",
            value: "health",
        }),
        ("ra", "stam" | "stamina" | "restam") => Ok(Word::Vitals {
            key: "one_touch",
            value: "stamina",
        }),
        ("ra", "mana" | "remana") => Ok(Word::Vitals {
            key: "one_touch",
            value: "mana",
        }),
        // RynthAi's `/ra hunt fence <x> <y> <radius> [walk]` and `/ra hunt fence off`.
        ("ra", "hunt") if w(1) == "fence" => Ok(Word::Hunt(
            "huntfence".into(),
            words.get(2..).map(|w| w.join(" ")).unwrap_or_default(),
        )),
        ("ra", "hunt") => Ok(Word::HuntWord(words.get(1..).unwrap_or_default().to_vec())),
        ("vt" | "mt", "opt") if crate::automation::hunt::is_option(&w(2)) => {
            match (w(1).as_str(), words.get(3..)) {
                ("set", Some(v)) if !v.is_empty() => Ok(Word::Hunt(w(2), v.join(" "))),
                ("get", _) => Ok(Word::GetSetting(words[2].clone())),
                _ => Err(format!("/{verb} opt set {} <value>.", words[2])),
            }
        }
        ("ub", "autovendor" | "vendor") => VendorWord::read(words).map(Word::Vendor),
        ("ub", "packsort" | "packsortscansort" | "packsortscanforcesort") => {
            Ok(Word::RynthSort("now".to_owned()))
        }
        ("ub", "packsortshow" | "packsortlist") => Ok(Word::RynthSort("status".to_owned())),
        ("ub", "opt") if w(2).starts_with("autovendor.") => {
            let value = words.get(3..).map(|v| v.join(" ")).unwrap_or_default();
            let (name, key) = auto_vendor::OPTIONS
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&words[2]))
                .ok_or_else(|| {
                    format!(
                        "{} is not an option this client's automation has.",
                        words[2]
                    )
                })?;
            match w(1).as_str() {
                "get" => Ok(Word::VendorOption(key, None)),
                "set" if !value.trim().is_empty() => Ok(Word::VendorOption(key, Some(value))),
                _ => Err(format!(
                    "/ub opt set {name} <value>, or /ub opt get {name}."
                )),
            }
        }
        // Project Storm's switches, by the option each is (`UbStormSwitch`).
        ("ub", "meta" | "combat" | "sloot") => {
            let rest = words.get(2..).map(|r| r.join(" ")).unwrap_or_default();
            let option = match first.as_str() {
                "meta" => "EnableMeta",
                "combat" => "EnableCombat",
                _ => "EnableLooting",
            };
            let vt = |line: String| {
                let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
                read("vt", &words)
            };
            match (first.as_str(), w(1).as_str()) {
                (_, "on") => vt(format!("opt set {option} true")),
                (_, "off") => vt(format!("opt set {option} false")),
                (_, "" | "status") => vt(format!("opt get {option}")),
                ("meta", "load") if !rest.is_empty() => vt(format!("meta load {rest}")),
                ("meta", "state") if !rest.is_empty() => vt(format!("setmetastate {rest}")),
                ("meta", _) => Err("Usage: /ub meta on|off|status|load <name>|state <name>".into()),
                (f, _) => Err(format!("Usage: /ub {f} on|off|status")),
            }
        }
        ("vt" | "mt" | "ub", "opt") => {
            let name = words.get(2).map(String::as_str).unwrap_or_default();
            let value = words.get(3..).map(|v| v.join(" ")).unwrap_or_default();
            if metawords::nothing_to_do(name) {
                return Ok(Word::Noted(format!(
                    "{name} needs no setting here: Pyreal's meta expressions already answer \
                     UtilityBelt's functions."
                )));
            }
            if metawords::setting_of(name).is_some() {
                return match w(1).as_str() {
                    "set" if !value.trim().is_empty() => Ok(Word::Setting(name.to_owned(), value)),
                    "get" => Ok(Word::GetSetting(name.to_owned())),
                    _ => Err(format!("/{verb} opt set {name} <value>.")),
                };
            }
            let f = crate::calls::vtank_option(name).ok_or_else(|| {
                if name.is_empty() {
                    format!("/{verb} opt set <option> <value>, or /{verb} opt get <option>.")
                } else {
                    metawords::unavailable(name).unwrap_or_else(|| {
                        format!("{name} is not an option this client's automation has.")
                    })
                }
            })?;
            match w(1).as_str() {
                "get" => Ok(Word::Get(f)),
                "set" => {
                    let on = metawords::truth(&w(3))
                        .ok_or_else(|| format!("{name} is set to true or false."))?;
                    Ok(Word::Set(f, on))
                }
                _ => Err(format!(
                    "/{verb} opt set <option> <value>, or /{verb} opt get <option>."
                )),
            }
        }
        ("vt", "reverseroute") => match w(1).as_str() {
            "" => Ok(Word::ReverseRoute(None)),
            "true" | "on" | "yes" | "1" => Ok(Word::ReverseRoute(Some(true))),
            "false" | "off" | "no" | "0" => Ok(Word::ReverseRoute(Some(false))),
            _ => Err("Usage: /vt reverseroute [true|false]".into()),
        },
        ("vt", "reverseroutequery") => Ok(Word::RouteWay),
        ("vt", "nav") if w(1) == "load" => {
            named(words, "/vt nav load takes the name of a route.").map(Word::NavLoad)
        }
        ("vt", "loot" | "lootprofile" | "looting") if w(1) == "load" => {
            named(words, "/vt loot load takes the name of a loot profile.").map(Word::LootLoad)
        }
        ("vt", "forcebuff") => Ok(Word::ForceBuff(true)),
        ("vt", "cancelforcebuff" | "cancelbuff") => Ok(Word::ForceBuff(false)),
        ("vt", "setattackbar") => words
            .get(1)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|x| x.is_finite() && *x >= 0.0)
            .map(Word::AttackBar)
            .ok_or_else(|| "/vt setattackbar takes the bar from 0 to 1.".to_owned()),
        (v, f) if not_here(v, f).is_some() => Err(format!(
            "/{verb} {} is not available here: {}.",
            words.join(" "),
            not_here(v, f).unwrap_or_default()
        )),
        (v, f)
            if RUNNERS.contains(&(v, f))
                || (if v == "vt" {
                    is_jump(f)
                } else {
                    is_use_word(f)
                }) =>
        {
            Ok(Word::MetaLine(format!("/{verb} {}", words.join(" "))))
        }
        _ => Err(format!(
            "Unknown automation command /{verb} {}. Enter /ra help for available commands.",
            words.join(" ")
        )
        .replace(" . Enter", ". Enter")),
    }
}

/// RynthAi's words the interface answers by opening or closing one of its windows, or by asking
/// the client: `clearbusy`, and `owncorpse` with `go` or `stop`.
pub const WINDOW_WORDS: [&str; 16] = [
    "buttons",
    "button",
    "spells",
    "miniremote",
    "remote",
    "hub",
    "quests",
    "itemhud",
    "huds",
    "daynight",
    "bar",
    "clearbusy",
    "owncorpse",
    "mycorpse",
    "atlas",
    "acmaps",
];

/// Whether a [`Word::Window`] line does more than show something.
#[must_use]
pub fn window_word_acts(line: &str) -> bool {
    let mut words = line.split_whitespace().skip(1);
    let mut next = || words.next().unwrap_or_default().to_ascii_lowercase();
    match next().as_str() {
        "clearbusy" => true,
        "owncorpse" | "mycorpse" => ["go", "stop"].contains(&next().as_str()),
        _ => false,
    }
}

/// `line` with what follows the first of `words`.
fn line_as(line: &str, words: &[String]) -> String {
    let rest = words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    format!("{line} {rest}").trim_end().to_owned()
}

/// A word of [`switch_of`] with what follows it.
fn switch_word(verb: &str, arg: &str) -> Result<Word, String> {
    let s = switch_of(verb).ok_or("There is no such switch.")?;
    if verb == "chests" && !["", "status"].contains(&arg) {
        return Err(
            "/ra chests says whether Loot Nearby Chests is on. Change it in RynthSuite Settings under Looting."
                .to_owned(),
        );
    }
    // RynthAi's `/ra chests`, `/ra dfheight` and `/ra buffitems` say how it stands with nothing
    // after them, and its others toggle.
    let bare = if ["chests", "dfheight", "buffitems"].contains(&verb) {
        SwitchTo::Read
    } else {
        SwitchTo::Toggle
    };
    Ok(Word::Switch(
        s,
        match arg {
            "" => bare,
            "toggle" => SwitchTo::Toggle,
            "status" | "list" => SwitchTo::Read,
            "on" | "1" | "true" => SwitchTo::To(true),
            "off" | "0" | "false" => SwitchTo::To(false),
            _ => return Err(format!("/ra {verb} takes on, off or status.")),
        },
    ))
}

/// RynthAi's looting words after `/ra`.
fn loot_word(words: &[String]) -> Result<LootWord, String> {
    let w = |i: usize| {
        words
            .get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let rest = |i: usize| words.get(i..).map(|r| r.join(" ")).unwrap_or_default();
    let onoff = |v: &str, usage: &str| match v {
        "on" => Ok("yes".to_owned()),
        "off" => Ok("no".to_owned()),
        _ => Err(usage.to_owned()),
    };
    let set = |key, value: String| Ok(LootWord::Set(key, value));
    match (w(0).as_str(), w(1).as_str()) {
        ("loot", "why") => Ok(LootWord::Why),
        ("loot", "today") => match w(2).as_str() {
            "" => Ok(LootWord::Today(None)),
            "clear" if w(3) == "all" && words.len() == 4 => Ok(LootWord::Today(Some(None))),
            "clear" if !rest(3).trim().is_empty() => {
                Ok(LootWord::Today(Some(Some(rest(3).trim().to_owned()))))
            }
            _ => Err("/ra loot today, or /ra loot today clear with a rule's name or all.".into()),
        },
        ("loot", "mode") if matches!(w(2).as_str(), "profile" | "rares") => {
            set("rynth_loot_mode", w(2))
        }
        ("loot", _) => Err("/ra loot why, /ra loot today, or /ra loot mode profile|rares.".into()),
        ("groundloot", v) => {
            let v = onoff(v, "/ra groundloot on, or /ra groundloot off.")?;
            set("rynth_ground_loot", v)
        }
        ("lootname", "add") if !rest(2).trim().is_empty() => Ok(LootWord::Name(rest(2), true)),
        ("lootname", "remove" | "delete") if !rest(2).trim().is_empty() => {
            Ok(LootWord::Name(rest(2), false))
        }
        ("lootname", "clear") => set("rynth_loot_names", String::new()),
        ("lootname", "radius" | "range") if w(2).parse::<f32>().is_ok() => {
            set("rynth_loot_name_radius_yards", w(2))
        }
        ("lootname", "" | "list" | "status") => Ok(LootWord::Names),
        ("lootname", _) => {
            Err("/ra lootname add|remove <name>, list, radius <yards> or clear.".into())
        }
        ("itemtool", "chest") => match w(2).as_str() {
            "set" => Ok(LootWord::PickChest),
            "key" => Ok(LootWord::PickKey),
            "start" => Ok(LootWord::ChestRun(true)),
            "stop" => Ok(LootWord::ChestRun(false)),
            _ => Err("/ra itemtool chest set, key, start or stop.".into()),
        },
        ("itemtool", "relock") if w(2).parse::<u32>().is_ok() => {
            set("rynth_chest_relock_seconds", w(2))
        }
        ("itemtool", _) => Err(
            "/ra itemtool chest set, key, start or stop, and /ra itemtool relock <seconds>.".into(),
        ),
        ("aetheria", "unbox" | "now") => Ok(LootWord::Now("rynth_unbox_now")),
        ("aetheria", v) => {
            let v = onoff(v, "/ra aetheria unbox, on or off.")?;
            set("rynth_unbox_aetheria", v)
        }
        ("autocram", "") => Ok(LootWord::Now("rynth_cram_now")),
        ("autocram", v) => {
            let v = onoff(v, "/ra autocram, /ra autocram on or off.")?;
            set("rynth_auto_cram", v)
        }
        ("autostack", "") => Ok(LootWord::Now("rynth_stack_now")),
        ("autostack", v) => {
            let v = onoff(v, "/ra autostack, /ra autostack on or off.")?;
            set("rynth_auto_stack", v)
        }
        _ => Err("The client's automation doesn't answer that /ra word.".into()),
    }
}

/// The name after a word's first two (`nav load <name>`), or `usage`.
fn named(words: &[String], usage: &str) -> Result<String, String> {
    let name = words.get(2..).map(|w| w.join(" ")).unwrap_or_default();
    let name = name.trim().trim_matches('"').trim().to_owned();
    if name.is_empty() {
        Err(usage.to_owned())
    } else {
        Ok(name)
    }
}

/// The words `dereth.botwords` answers through the plugin interface and the world's policy.
pub const RUNNERS: &[(&str, &str)] = &[
    ("mt", "exit"),
    ("mt", "quit"),
    ("mt", "logout"),
    ("mt", "logoff"),
    ("vt", "echo"),
    ("vt", "mexec"),
    ("vt", "tapjump"),
    ("ub", "mexec"),
    ("ub", "myquests"),
    ("ub", "clearallvars"),
    ("ub", "combatstate"),
    ("mt", "combatstate"),
    ("ub", "fellow"),
    ("mt", "fellow"),
    ("ub", "face"),
    ("mt", "face"),
    ("ub", "close"),
    ("ub", "portal"),
    ("ub", "portalp"),
    ("ub", "closestportal"),
    ("ub", "delay"),
    ("ub", "count"),
    ("ub", "prepclick"),
    ("ra", "fellow"),
];

/// UtilityBelt's jump with the keys held after it (`jumpsw`), which `/vt` takes too.
fn is_jump(first: &str) -> bool {
    first
        .strip_prefix("jump")
        .is_some_and(|r| r.chars().all(|c| "swzxc".contains(c)))
}

/// A Mag-Tools or UtilityBelt word for using, selecting, giving, looting, dropping, casting or
/// jumping, by its first word (`usep`, `givep`, `jumpsw`).
fn is_use_word(first: &str) -> bool {
    let stem = |s: &str| first.strip_prefix(s);
    stem("use").is_some_and(|r| ["", "i", "l", "p", "ip", "pi", "lp", "pl"].contains(&r))
        || stem("select").is_some_and(|r| ["", "i", "l", "p", "ip", "pi", "lp", "pl"].contains(&r))
        || [
            "give", "givep", "givexp", "givepp", "givea", "giveap", "giveaxp", "giveapp", "loot",
            "lootp", "drop", "dropp", "cast", "castp",
        ]
        .contains(&first)
        || is_jump(first)
        || stem("sjump").is_some_and(|r| r.chars().all(|c| "wzxc".contains(c)))
}

/// Why a bot's word metas use is not available here, by its verb and first word.
#[must_use]
pub fn not_here(verb: &str, first: &str) -> Option<&'static str> {
    Some(match (verb, first) {
        ("vt", "deletemonster") => "Pyreal keeps no list of monsters to delete from",
        ("vt", "addnavpt") => "routes are recorded in the Navigation window",
        ("vt", "settings") => {
            "Pyreal keeps one set of settings per character; VTank's profiles are imported, not \
             loaded by name"
        }
        ("vt", "equipitemsfor") => "Auto-Combat wields what each monster's rule names by itself",
        ("ub", "click") | ("mt", "click" | "send") => {
            "Pyreal's automation doesn't press keys or click the screen"
        }
        ("ub", "clearbugged") => "Pyreal keeps no list of bugged objects",
        ("ub", "packsortreload" | "packsortscan" | "packsortscanforce") => {
            "RynthSort reads its rules itself"
        }
        ("ub", "bc") => "Pyreal's metas don't broadcast lines to other clients",
        ("ub", "ig" | "igp") => "Pyreal's automation has no UtilityBelt item giver",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{read, Word};
    use pyreal_plugin_api::BotFeature;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_scroll_crafting_words_read() {
        use super::ScribeWord as S;
        let scribe = |s: &str| read("ra", &words(s));
        let ok = |w: S| Ok(Word::Scribe(w));
        assert_eq!(scribe("scribe"), ok(S::Status));
        assert_eq!(scribe("scribe make all"), ok(S::MakeAll));
        assert_eq!(
            scribe("scribe make Focus Self"),
            ok(S::Make("Focus Self".into()))
        );
        assert_eq!(scribe("scribe read all"), ok(S::ReadAll));
        assert_eq!(scribe("scribe yes"), ok(S::Confirm(true)));
        assert_eq!(scribe("scribe stop"), ok(S::Stop));
        assert_eq!(scribe("scribe readafter off"), ok(S::ReadAfter(false)));
        assert!(scribe("scribe make").is_err());
        assert!(scribe("scribe readafter maybe").is_err());
    }

    #[test]
    fn the_heal_others_word_reads_on_off_toggle_and_status() {
        use super::HealOthersWord as H;
        let ho = |s: &str| read("ra", &words(s));
        assert_eq!(ho("healothers"), Ok(Word::HealOthers(None)));
        assert_eq!(ho("healothers on"), Ok(Word::HealOthers(Some(H::On))));
        assert_eq!(ho("healothers OFF"), Ok(Word::HealOthers(Some(H::Off))));
        assert_eq!(
            ho("healothers status"),
            Ok(Word::HealOthers(Some(H::Status)))
        );
        assert!(ho("healothers maybe").is_err());
    }

    #[test]
    fn the_combat_word_turns_the_combat_switch() {
        let ra = |s: &str| read("ra", &words(s));
        assert_eq!(ra("combat on"), Ok(Word::Set(BotFeature::Combat, true)));
        assert_eq!(ra("combat OFF"), Ok(Word::Set(BotFeature::Combat, false)));
        assert_eq!(ra("combat"), Ok(Word::Get(BotFeature::Combat)));
        assert!(ra("combat maybe").is_err());
    }

    #[test]
    fn the_left_out_buffs_word_reads() {
        assert_eq!(read("ra", &words("buff skipped")), Ok(Word::BuffsLeftOut));
    }

    #[test]
    fn the_no_recharge_word_reads_its_vitals_and_on_off_or_toggle() {
        use crate::automation::metawords::{asker, Asker};
        let no = |s: &str| read("ra", &words(s));
        let word = |vitals, on| Ok(Word::NoRecharge { vitals, on });
        let all = [true; 3];
        assert_eq!(no("norecharge"), word(all, None));
        assert_eq!(no("NoRecharge on"), word(all, Some(true)));
        assert_eq!(no("norecharge 0"), word(all, Some(false)));
        assert_eq!(no("norecharge all off"), word(all, Some(false)));
        assert_eq!(no("rechargehold false"), word(all, Some(false)));
        for (name, vitals) in [
            ("hp", [true, false, false]),
            ("health", [true, false, false]),
            ("heal", [true, false, false]),
            ("st", [false, true, false]),
            ("stam", [false, true, false]),
            ("stamina", [false, true, false]),
            ("mn", [false, false, true]),
            ("mana", [false, false, true]),
        ] {
            assert_eq!(
                no(&format!("norecharge {name}")),
                word(vitals, None),
                "{name}"
            );
            assert_eq!(
                no(&format!("norecharge {name} 1")),
                word(vitals, Some(true)),
                "{name}"
            );
            assert_eq!(
                no(&format!("norecharge {name} toggle")),
                word(vitals, None),
                "{name}"
            );
        }
        let e = no("norecharge wings").expect_err("no such vital");
        assert!(e.starts_with(super::NO_RECHARGE_USAGE), "{e}");
        let e = no("norecharge mana maybe").expect_err("no such value");
        assert!(e.starts_with(super::NO_RECHARGE_USAGE), "{e}");
        assert!(read("vt", &words("norecharge")).is_err());
        let w = no("norecharge").expect("reads");
        assert_eq!(asker(&w), Asker::Feature(BotFeature::Vitals));
    }

    #[test]
    fn the_recharge_and_one_touch_words_read_as_auto_heals_settings() {
        use crate::automation::metawords::{asker, Asker};
        let vitals = |key, value| Ok(Word::Vitals { key, value });
        for (typed, key, value) in [
            ("recharge", "recharge_now", ""),
            ("heal", "one_touch", "health"),
            ("HealMe", "one_touch", "health"),
            ("onetouchheal", "one_touch", "health"),
            ("stam", "one_touch", "stamina"),
            ("stamina", "one_touch", "stamina"),
            ("restam", "one_touch", "stamina"),
            ("mana", "one_touch", "mana"),
            ("remana", "one_touch", "mana"),
        ] {
            let w = read("ra", &words(typed));
            assert_eq!(w, vitals(key, value), "{typed}");
            assert_eq!(
                asker(&w.expect("reads")),
                Asker::Feature(BotFeature::Vitals),
                "{typed}"
            );
        }
        assert!(read("vt", &words("recharge")).is_err());
        let e = super::help();
        assert!(
            e.contains("/ra recharge, /ra norecharge, /ra heal, /ra stam, /ra mana"),
            "{e}"
        );
    }

    #[test]
    fn rynthais_pet_element_word_reads_or_sets_it() {
        use crate::automation::metawords::{asker, Asker};
        let pet = |s: &str| read("ra", &words(s));
        for typed in ["petelement", "petelement status", "PetElement Status"] {
            let w = pet(typed).expect("reads");
            assert_eq!(w, Word::PetElement(None), "{typed}");
            assert_eq!(asker(&w), Asker::Anyone, "{typed}");
        }
        let w = pet("petelement Fire").expect("reads");
        assert_eq!(w, Word::PetElement(Some("fire".into())));
        assert_eq!(asker(&w), Asker::Feature(BotFeature::Combat));
        assert_eq!(
            pet("petelement any"),
            Ok(Word::PetElement(Some("any".into())))
        );
    }

    #[test]
    fn rynthais_ammo_word_reads_for_anyone_and_changes_for_auto_combat() {
        use crate::automation::metawords::{asker, Asker};
        let ammo = |s: &str| read("ra", &words(s)).expect("reads");
        assert_eq!(ammo("ammo"), Word::Ammo(Vec::new()));
        assert_eq!(
            ammo("ammo auto below 250"),
            Word::Ammo(words("auto below 250"))
        );
        for typed in [
            "ammo",
            "ammo status",
            "ammo show",
            "ammo kind",
            "ammo auto",
            "ammo auto status",
            "ammo auto below",
        ] {
            assert_eq!(asker(&ammo(typed)), Asker::Anyone, "{typed}");
        }
        for typed in [
            "ammo make",
            "ammo stop",
            "ammo kind deadly",
            "ammo auto on",
            "ammo auto upto 900",
        ] {
            assert_eq!(
                asker(&ammo(typed)),
                Asker::Feature(BotFeature::Combat),
                "{typed}"
            );
        }
        assert!(read("vt", &words("ammo")).is_err());
    }

    #[test]
    fn rynthais_pets_word_shows_hides_or_toggles_the_pets_tab() {
        use crate::automation::metawords::{asker, Asker};
        let pets = |s: &str| read("ra", &words(s));
        assert_eq!(pets("pets"), Ok(Word::PetsWindow("toggle".into())));
        assert_eq!(pets("pets Show"), Ok(Word::PetsWindow("show".into())));
        assert_eq!(pets("pet hide"), Ok(Word::PetsWindow("hide".into())));
        assert_eq!(asker(&Word::PetsWindow("show".into())), Asker::Anyone);
        assert!(pets("pets sideways").is_err());
        assert!(read("vt", &words("pets")).is_err());
    }

    #[test]
    fn rynthais_looting_words_read() {
        use super::LootWord as L;
        let loot = |s: &str| read("ra", &words(s));
        let ok = |w: L| Ok(Word::Loot(w));
        assert!(loot("looter rynth").is_err(), "there is one looter");
        assert_eq!(loot("loot why"), ok(L::Why));
        assert_eq!(
            loot("loot mode rares"),
            ok(L::Set("rynth_loot_mode", "rares".into()))
        );
        assert_eq!(
            loot("lootname add Lead Scarab"),
            ok(L::Name("Lead Scarab".into(), true))
        );
        assert_eq!(loot("lootname"), ok(L::Names));
        assert_eq!(loot("itemtool chest set"), ok(L::PickChest));
        assert_eq!(loot("itemtool chest start"), ok(L::ChestRun(true)));
        assert_eq!(
            loot("itemtool relock 60"),
            ok(L::Set("rynth_chest_relock_seconds", "60".into()))
        );
        assert_eq!(loot("autostack"), ok(L::Now("rynth_stack_now")));
        assert_eq!(
            loot("groundloot on"),
            ok(L::Set("rynth_ground_loot", "yes".into()))
        );
        assert!(loot("loot mode everything").is_err());
        assert!(loot("itemtool relock soon").is_err());
    }

    #[test]
    fn salvage_words_read_and_only_the_player_and_metas_may_salvage_with_them() {
        use super::LootWord as L;
        use crate::automation::metawords::{asker, Asker};
        let ok = |w: L| Ok(Word::Loot(w));
        let main = "opt set AutoSalvage.OnlyFromMainPack false";
        assert_eq!(
            read("ub", &words("autosalvage")),
            ok(L::SalvageCarried(false))
        );
        assert_eq!(
            read("ra", &words("autosalvage force")),
            ok(L::SalvageCarried(true))
        );
        assert_eq!(read("ra", &words("salvstate")), ok(L::SalvageState));
        assert_eq!(
            read("ub", &words(main)),
            ok(L::Set("rynth_salvage_main_only", "no".into()))
        );
        assert_eq!(
            read("ub", &words("opt get autosalvage.onlyfrommainpack")),
            ok(L::SalvageMainOnly)
        );
        assert!(read("ub", &words("autosalvage everything")).is_err());
        for acts in ["autosalvage force", main] {
            let word = read("ub", &words(acts)).expect("reads");
            assert_eq!(asker(&word), Asker::Runner, "{acts}");
        }
    }

    #[test]
    fn the_dungeon_explore_and_patrol_words_read_with_what_follows() {
        use crate::automation::metawords::{asker, Asker};
        let explore = |s: &str| read("ra", &words(s));
        assert_eq!(
            explore("dunnav-explore lever 7001 door 7000 plate"),
            Ok(Word::DunNav {
                explore: true,
                args: ["lever", "7001", "door", "7000", "plate"]
                    .map(str::to_owned)
                    .to_vec(),
            })
        );
        assert_eq!(
            explore("dunnav-explore"),
            Ok(Word::DunNav {
                explore: true,
                args: Vec::new(),
            })
        );
        let patrol = explore("dunnav-patrol").expect("reads");
        assert_eq!(
            patrol,
            Word::DunNav {
                explore: false,
                args: Vec::new(),
            }
        );
        assert_eq!(asker(&patrol), Asker::Feature(BotFeature::CombatRoute));
        let status = explore("dunnav-explore status").expect("reads");
        assert_eq!(asker(&status), Asker::Anyone);
        assert!(read("vt", &words("dunnav-explore")).is_err());
    }

    #[test]
    fn the_hazard_words_read_with_what_follows_and_only_the_changes_ask_for_the_route() {
        use crate::automation::metawords::{asker, Asker};
        assert_eq!(
            read("ra", &words("hazard texture add 0x0500279C")),
            Ok(Word::Hazard(
                ["texture", "add", "0x0500279C"].map(str::to_owned).to_vec()
            ))
        );
        assert_eq!(read("ra", &words("hazard")), Ok(Word::Hazard(Vec::new())));
        assert_eq!(
            read("ra", &words("nav load VirindiTank/Hive Loop")),
            Ok(Word::NavLoad("VirindiTank/Hive Loop".into()))
        );
        assert_eq!(
            read("ra", &words("NavTrail route Back home")),
            Ok(Word::Nav {
                verb: "navtrail".into(),
                args: words("route Back home")
            })
        );
        assert!(read("vt", &words("hazard add")).is_err());
        for reads in [
            "hazard",
            "hazard list",
            "hazard near",
            "hazard surfaces",
            "hazard texture",
            "hazard texture list",
            "hazard help",
        ] {
            let w = read("ra", &words(reads)).expect("reads");
            assert_eq!(asker(&w), Asker::Anyone, "{reads}");
        }
        for changes in [
            "hazard add",
            "hazard del",
            "hazard learnhere",
            "hazard texture add 0x05000001",
            "hazard tex rm 0x05000001",
        ] {
            let w = read("ra", &words(changes)).expect("reads");
            assert_eq!(
                asker(&w),
                Asker::Feature(BotFeature::CombatRoute),
                "{changes}"
            );
        }
    }

    #[test]
    fn the_common_command_words_read_as_the_automation_asks() {
        assert_eq!(read("vt", &words("start")), Ok(Word::Start));
        assert_eq!(read("ra", &words("Resume")), Ok(Word::Start));
        assert_eq!(read("ra", &words("stop")), Ok(Word::Stop));
        assert_eq!(read("ra", &words("pause")), Ok(Word::Pause(60)));
        assert_eq!(read("ra", &words("pause 5000")), Ok(Word::Pause(3600)));
        assert_eq!(read("ra", &words("pause 0")), Ok(Word::Pause(1)));
        assert_eq!(read("ra", &words("panic")), Ok(Word::Panic));
        assert_eq!(
            read("vt", &words("opt set EnableCombat false")),
            Ok(Word::Set(BotFeature::Combat, false))
        );
        assert_eq!(
            read("mt", &words("opt set enablelooting 1")),
            Ok(Word::Set(BotFeature::Loot, true))
        );
        assert_eq!(
            read("vt", &words("opt get EnableBuffing")),
            Ok(Word::Get(BotFeature::SelfBuff))
        );
        assert_eq!(
            read("vt", &words("meta load Colier Mines Hunt")),
            Ok(Word::MetaLoad("Colier Mines Hunt".into()))
        );
        assert_eq!(
            read("vt", &words("setmetastate Sell")),
            Ok(Word::MetaState("Sell".into()))
        );
        assert!(read("vt", &words("meta load")).is_err());
        assert_eq!(
            read("ra", &words("hunt fence 24000 33000 120")),
            Ok(Word::Hunt("huntfence".into(), "24000 33000 120".into()))
        );
        assert_eq!(
            read("ra", &words("hunt fence off")),
            Ok(Word::Hunt("huntfence".into(), "off".into()))
        );
        assert_eq!(
            read("vt", &words("opt set OutdoorHuntRadius 250")),
            Ok(Word::Hunt("outdoorhuntradius".into(), "250".into()))
        );
        assert_eq!(
            read("ra", &words("hunt radius 5")),
            Ok(Word::HuntWord(words("radius 5")))
        );
    }

    #[test]
    fn the_metas_most_used_host_words_read_as_the_automation_asks() {
        assert_eq!(
            read("vt", &words("nav load LifestoneRecall")),
            Ok(Word::NavLoad("LifestoneRecall".into()))
        );
        assert_eq!(
            read("vt", &words("loot load MK.utl")),
            Ok(Word::LootLoad("MK.utl".into()))
        );
        assert_eq!(
            read("vt", &words("looting load AunRalirea.utl")),
            Ok(Word::LootLoad("AunRalirea.utl".into()))
        );
        assert!(read("vt", &words("nav load")).is_err());
        assert_eq!(read("vt", &words("forcebuff")), Ok(Word::ForceBuff(true)));
        assert_eq!(
            read("vt", &words("cancelforcebuff")),
            Ok(Word::ForceBuff(false))
        );
        assert_eq!(read("vt", &words("cancelbuff")), Ok(Word::ForceBuff(false)));
        assert_eq!(
            read("vt", &words("setattackbar .8")),
            Ok(Word::AttackBar(0.8))
        );
        assert!(read("vt", &words("setattackbar full")).is_err());
        assert_eq!(
            read("vt", &words("opt set AttackDistance .018")),
            Ok(Word::Setting("AttackDistance".into(), ".018".into()))
        );
        assert_eq!(
            read("mt", &words("opt set SummonPets true")),
            Ok(Word::Setting("SummonPets".into(), "true".into()))
        );
        assert!(matches!(
            read("ub", &words("opt set vtank.patchexpressionengine true")),
            Ok(Word::Noted(_))
        ));
    }

    #[test]
    fn a_word_or_option_pyreal_has_nothing_for_says_it_is_not_available_here() {
        let e = read("vt", &words("opt set DoorIDRange 5")).expect_err("no such range");
        assert_eq!(
            e,
            "DoorIDRange is not available here: Pyreal knows every door near without a range."
        );
        let e = read("vt", &words("deletemonster")).expect_err("no list");
        assert!(
            e.starts_with("/vt deletemonster is not available here: "),
            "{e}"
        );
        let e = read(
            "ub",
            &words("opt set inventorymanager.treatstackassingleitem true"),
        )
        .expect_err("no manager");
        assert!(e.contains("is not available here"), "{e}");
        // The words that act on the world: the client's meta runner does them, whoever asks.
        for (verb, typed) in [
            ("mt", "usep Portal"),
            ("ub", "jumpsw 90 500"),
            ("mt", "sjumpw 500"),
            ("vt", "jumpsw 90 500"),
            ("vt", "jump 500"),
            ("ub", "givexp Pyreal to Mule"),
            ("mt", "loot Pyreal Mote"),
            ("ra", "loot Pyreal Mote"),
            ("ub", "delay 500 /ra stop"),
            ("ub", "portalp Gateway"),
            ("ub", "prepclick yes 30"),
            ("ub", "fellow dismiss Alt"),
        ] {
            assert_eq!(
                read(verb, &words(typed)),
                Ok(Word::MetaLine(format!("/{verb} {typed}")))
            );
        }
        // The windows' words, and those `/ra loot` keeps for itself.
        assert_eq!(
            read("ra", &words("ginv pyreal mote")),
            Ok(Word::Window("/ra ginv pyreal mote".to_owned()))
        );
        assert_eq!(
            read("ub", &words("xp 126")),
            Ok(Word::Window("/ub xp 126".to_owned()))
        );
        assert!(matches!(read("ra", &words("loot why")), Ok(Word::Loot(_))));
    }

    #[test]
    fn project_storms_switches_and_the_routes_way_round_are_read() {
        for (typed, same) in [
            ("combat on", "opt set EnableCombat true"),
            ("sloot off", "opt set EnableLooting false"),
            ("meta status", "opt get EnableMeta"),
            ("meta state Hunt", "setmetastate Hunt"),
        ] {
            let (ub, vt) = (read("ub", &words(typed)), read("vt", &words(same)));
            assert!(ub.is_ok(), "{typed}: {ub:?}");
            assert_eq!(ub, vt, "{typed}");
        }
        for (typed, want) in [("", None), (" true", Some(true)), (" false", Some(false))] {
            assert_eq!(
                read("vt", &words(&format!("reverseroute{typed}"))),
                Ok(Word::ReverseRoute(want))
            );
        }
        assert!(read("vt", &words("reverseroute sideways")).is_err());
        for (typed, nav, loot, on) in [
            ("navprio on", true, false, Some(true)),
            ("lootprio off", false, true, Some(false)),
            ("navlootprio", true, true, None),
        ] {
            assert_eq!(
                read("ra", &words(typed)),
                Ok(Word::Boost { nav, loot, on }),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_word_the_client_does_not_answer_says_what_it_does_answer() {
        assert_eq!(
            read("ub", &words("mexec 1+1")),
            Ok(Word::MetaLine("/ub mexec 1+1".to_owned()))
        );
        let e = read("ra", &words("")).expect_err("no word");
        assert!(
            e.starts_with("Unknown automation command /ra. Enter /ra help"),
            "{e}"
        );
        let e = read("vt", &words("opt set EnableFlying true")).expect_err("unknown");
        assert_eq!(
            e,
            "EnableFlying is not an option this client's automation has."
        );
        for no in ["maybe", "nan", "inf", ""] {
            assert!(read("vt", &words(&format!("opt set EnableCombat {no}"))).is_err());
        }
        assert!(read("ra", &words("pause soon")).is_err());
    }
    #[test]
    fn rynthais_words_for_what_a_window_holds_read() {
        use super::LootWord;
        use crate::automation::ra_words::{switch_of, SwitchTo};
        let ra = |s: &str| read("ra", &words(s));
        let switch = |v: &str, to| Ok(Word::Switch(switch_of(v).expect(v), to));
        assert_eq!(
            ra("fightselected"),
            switch("fightselected", SwitchTo::Toggle)
        );
        assert_eq!(ra("debuffall on"), switch("debuffall", SwitchTo::To(true)));
        assert_eq!(
            ra("meleewalls off"),
            switch("meleewalls", SwitchTo::To(false))
        );
        assert_eq!(ra("dfheight"), switch("dfheight", SwitchTo::Read));
        assert_eq!(ra("chests"), switch("chests", SwitchTo::Read));
        assert!(ra("chests on").is_err());
        assert!(ra("debuffall maybe").is_err());
        assert_eq!(ra("meleehigh"), Ok(Word::MeleeHeight("high")));
        assert_eq!(ra("power"), Ok(Word::Power(None)));
        assert_eq!(ra("power auto"), Ok(Word::Power(Some(None))));
        assert_eq!(ra("power 75"), Ok(Word::Power(Some(Some(75)))));
        assert!(ra("power 101").is_err());
        assert_eq!(ra("forcebuff"), Ok(Word::ForceBuff(true)));
        assert_eq!(ra("buff cancel"), Ok(Word::ForceBuff(false)));
        assert_eq!(
            ra("meta load Hunt One"),
            Ok(Word::MetaLoad("Hunt One".into()))
        );
        assert_eq!(ra("meta list"), Ok(Word::MetaList));
        assert_eq!(ra("metastate Idle"), Ok(Word::MetaState("Idle".into())));
        assert_eq!(ra("testitem"), Ok(Word::Loot(LootWord::Why)));
        assert_eq!(ra("quit"), Ok(Word::MetaLine("/mt quit".into())));
        assert_eq!(ra("mexec 1+1"), Ok(Word::MetaLine("/ub mexec 1+1".into())));
        assert_eq!(ra("xpreport 50"), Ok(Word::Window("/ra xp 50".into())));
        assert_eq!(
            ra("buttons hide"),
            Ok(Word::Window("/ra buttons hide".into()))
        );
        assert_eq!(
            ra("dfheight window"),
            Ok(Word::Window("/ra dfheight show".into()))
        );
        assert!(ra("gear2").is_err());
    }

    #[test]
    fn a_window_word_that_acts_is_not_any_plugins_to_send() {
        use crate::automation::metawords::{asker, Asker};
        let who = |s: &str| asker(&read("ra", &words(s)).expect(s));
        for shows in ["buttons", "spells show", "owncorpse", "find follow"] {
            assert_eq!(who(shows), Asker::Anyone, "{shows}");
        }
        for acts in [
            "clearbusy",
            "owncorpse go",
            "mycorpse stop",
            "settings save",
        ] {
            assert_eq!(who(acts), Asker::Runner, "{acts}");
        }
        assert_eq!(who("settings list"), Asker::Anyone);
    }

    #[test]
    fn every_word_answered_typed_is_one_the_player_is_told_of() {
        const RA: &str = "start stop pause panic combat recharge norecharge heal stam mana healothers \
             petelement pets ammo kits tinker autoconfirm scribe metamgr timed gear loot lootname \
             groundloot itemtool aetheria autocram autostack autosalvage salvstate nav navtrail navrec \
             dunnav-explore dunnav-patrol dunnav dunnav-to dunhunt camp dunroute dunpatrol-save hazard tradeshop \
             autotrade find ginv translate mobwhere hunt follow why help xp settings clearbusy quit \
             fightselected debuffall meleewalls dfheight power meleelow meleemid meleehigh forcebuff \
             cancelforcebuff buffprofile buffitems buffwanddefense addnavpt owncorpse lootcheck chests \
             setmetastate myquests spells quests buttons miniremote itemhud daynight bar";
        let unknown = "The client's automation doesn't answer";
        for word in words(RA) {
            let said = read("ra", &words(&word)).err().unwrap_or_default();
            assert!(!said.starts_with(unknown), "/ra {word}: {said}");
            let told = word == "stop"
                || word == "pause"
                || super::ANSWERED.contains(&format!("/ra {word}"));
            assert!(told, "/ra {word} is not told");
        }
        // And each word told is one it answers, with what is told after it.
        let told: Vec<&str> = super::ANSWERED.split([',', ' ', '.', '\n']).collect();
        for told in told.windows(3) {
            let [verb @ ("/ra" | "/vt" | "/ub"), word, next] = told else {
                continue;
            };
            if *word == "and" || *word == "with" {
                continue;
            }
            let said = read(&verb[1..], &words(&format!("{word} {next} load")))
                .err()
                .unwrap_or_default();
            assert!(!said.starts_with(unknown), "{verb} {word}: {said}");
        }
    }

    #[test]
    fn a_word_reads_in_any_case_and_random_words_are_answered_in_a_sentence() {
        assert_eq!(
            read("vt", &words("OPT SET enablecombat ON")),
            Ok(Word::Set(BotFeature::Combat, true))
        );
        const PIECES: [&str; 40] = [
            "start",
            "stop",
            "pause",
            "opt",
            "set",
            "get",
            "nav",
            "load",
            "meta",
            "loot",
            "why",
            "today",
            "clear",
            "hunt",
            "fence",
            "here",
            "off",
            "on",
            "scribe",
            "make",
            "all",
            "lootname",
            "add",
            "radius",
            "itemtool",
            "chest",
            "relock",
            "pets",
            "norecharge",
            "hp",
            "autovendor.enabled",
            "autotrade.enabled",
            "nan",
            "-1",
            "1e400",
            "99999999999999999999",
            "\u{e9}",
            "\"",
            "EnableCombat",
            "jump",
        ];
        // splitmix64, the same from one run to the next.
        let mut seed = 0x5EED_0006_u64;
        let mut below = |n: usize| {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            usize::try_from((z ^ (z >> 31)) % n as u64).unwrap_or(0)
        };
        for _ in 0..50_000 {
            let verb = super::BOT_VERBS[below(super::BOT_VERBS.len())];
            let typed: Vec<String> = (0..below(6))
                .map(|_| PIECES[below(PIECES.len())].to_owned())
                .collect();
            match read(verb, &typed) {
                Ok(Word::Pause(s)) => assert!((1..=3600).contains(&s)),
                Ok(Word::AttackBar(b)) => assert!(b.is_finite()),
                Ok(_) => {}
                Err(why) => assert!(!why.trim().is_empty(), "/{verb} {typed:?}"),
            }
        }
    }
}
