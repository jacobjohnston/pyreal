//! Where a ported row's value lives and how it is read and set: the dashboard's own settings, Where
//! to Hunt, Auto-Loot's row, the feature switches, Staying Safe, the engine's settings by name,
//! Pyreal's own options, or something to open or do. Reading and setting go through what those
//! windows already use, so a change here is the same change as theirs.

use std::collections::HashMap;

use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel::{HuntSet, Setting};

use super::ports::{self, Looter, Port};
use super::{draw, tabs, Data, HudAsk, Kind, Val, Windows};
use crate::rynth_colours;
use crate::ui::game::GameState;
use crate::ui::panels::automation::combat::{HuntAsk, Tune};
use crate::ui::panels::automation::{feature_gate, AutomationRequest, CombatRequest, LootAsk};
use crate::ui::panels::rynthai::METRES_PER_YARD;
use crate::ui::panels::{item_counts, tidy, WindowId};
use crate::ui::Outcome;
use pyreal_rynthai_panel::theme::Custom;

/// What the window says of a row whose setting has no character to read from.
pub const NO_CHARACTER: &str = "Needs a character in the world.";

/// What it says of a HUD size while the HUD Layout window holds the layout.
pub const LAYOUT_OPEN: &str = "Close the HUD Layout window first.";

/// What a row of the Rynth looter's alone says while Pyreal's is picked.
pub const ONLY_RYNTH: &str = "This is for RynthAi's looter. Pick it under Looter first.";

/// RynthAi's defaults for the six loot timers its looting reads.
const TIMER_DEFAULTS: [(&str, &str); 6] = [
    ("rynth.content_settle_ms", "100"),
    ("rynth.empty_corpse_ms", "300"),
    ("rynth.assess_window_ms", "300"),
    ("rynth.retry_timeout_ms", "1000"),
    ("rynth.open_retry_ms", "1500"),
    ("rynth.corpse_timeout_ms", "12000"),
];

/// What the colour rows and Reset Colours say under Pyreal's Theme.
pub const SCHEME_SETS: &str =
    "Pyreal's color scheme sets this. Pick Custom under Theme to change it.";

/// The Custom colours' names, in the Interface tab's order.
const COLOUR_ROLES: [&str; 8] = [
    "accent",
    "highlight",
    "background",
    "title bars",
    "buttons",
    "borders",
    "text",
    "muted text",
];

/// The colours Pyreal's Theme draws in the scheme in use.
fn scheme_colours(w: &Windows) -> Custom {
    w.rynth_settings
        .scheme_colours
        .unwrap_or_else(rynth_colours::own)
}

/// What it says of Where Is My Corpse with no corpse to go by.
pub const NO_CORPSE: &str = "There is no corpse of yours outdoors on record.";

/// What it says of Go To My Corpse while the route open has unsaved changes.
pub const ROUTE_UNSAVED: &str =
    "The route open in the Navigation window has unsaved changes. Save or close it first.";

/// What it says of Stop Going To My Corpse with no walk to stop.
pub const NO_CORPSE_WALK: &str = "Nothing is walking to your corpse.";

/// What it says of Bring Windows Back with nothing popped out.
pub const NOTHING_POPPED: &str = "No panel is popped out.";

/// What it says of Log Folder where Pyreal keeps no settings folder.
pub const NO_FOLDER: &str = "Pyreal has no settings folder here, so it writes no log.";

/// The folder of the settings folder the automation logs are written in.
pub const LOG_FOLDER: &str = "automation";

/// The HUD elements a size row can change, by the HUD layout's names.
pub const HUD_ELEMENTS: [&str; 3] = ["hotbars", "menu", "target"];

/// RynthAi's sizes in their places: 0 is its "Text size", which is Pyreal's own size.
const HUD_SIZES: [f32; 10] = [1.0, 0.3, 0.5, 0.7, 0.85, 1.0, 1.25, 1.5, 2.0, 2.5];

/// The place of 100% among them.
const HUD_USUAL: usize = 5;

/// Where Where to Hunt's values are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuntField {
    Range,
    Radius,
    Pick,
    OnLogin,
    /// How a route is walked.
    Walking(Tune),
}

/// Where Auto-Loot's row's values are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootField {
    Chests,
    CombineBags,
    /// None (0) for the Keep marks only, or a profile of the folder.
    Profile,
    /// Pyreal's looter (0) or RynthAi's.
    Looter,
}

/// How the engine words a setting, and how that reads as the row's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// `yes` or `no`.
    Flag,
    /// A number, in the row's own unit.
    Num,
    /// Kept as whole minutes, shown by the row as seconds.
    Seconds,
    /// Kept as metres, shown by the row as yards.
    Yards,
    /// A list: the engine's word for each choice in order; empty for one Pyreal has not.
    Words(&'static [&'static str]),
    Text,
}

/// A number to two places.
fn hundredths(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

impl Code {
    /// The row's value for the engine's `word`; `None` for a word this can't read.
    #[must_use]
    pub fn read(self, word: &str) -> Option<Val> {
        let number = || word.parse::<f64>().ok().filter(|n| n.is_finite());
        match self {
            Self::Flag => Some(Val::Bool(word == "yes")),
            Self::Num => number().map(Val::Num),
            Self::Seconds => number().map(|m| Val::Num(m * 60.0)),
            Self::Yards => number().map(|m| Val::Num(hundredths(m / f64::from(METRES_PER_YARD)))),
            Self::Words(words) => words
                .iter()
                .position(|w| !w.is_empty() && *w == word)
                .map(Val::Pick),
            Self::Text => Some(Val::Text(word.to_owned())),
        }
    }

    /// The engine's word for the row's value `val`; `None` for a choice Pyreal has not.
    #[must_use]
    pub fn write(self, val: &Val) -> Option<String> {
        let n = number(val);
        let shown = |n: f64| draw::shown(n, false);
        match self {
            Self::Flag => Some(if n > 0.5 { "yes" } else { "no" }.to_owned()),
            Self::Num => Some(shown(n)),
            Self::Seconds => Some(shown((n / 60.0).round())),
            Self::Yards => Some(shown(hundredths(n * f64::from(METRES_PER_YARD)))),
            Self::Words(words) => match val {
                Val::Pick(i) => words
                    .get(*i)
                    .filter(|w| !w.is_empty())
                    .map(|w| (*w).to_owned()),
                _ => None,
            },
            Self::Text => match val {
                Val::Text(t) => Some(t.trim().to_owned()),
                _ => None,
            },
        }
    }
}

/// Which of the navigation marks' display settings a row sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkField {
    Ring,
    Line,
    Labels,
    Guide,
    /// Show Line of Sight, and the lines to the other monsters tested.
    Los,
    LosOthers,
}

/// Which of RynthSuite's views of the land a character can't cross a row sets
/// ([`crate::land_view`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandField {
    /// RynthAi's Show Terrain Passability.
    Terrain,
    /// RynthNav's Navmesh View rows.
    Mesh,
    Floor,
    Walls,
    Radius,
    Detail,
}

/// One of Pyreal's own client settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
    /// RynthSuite's Theme: Pyreal's (0) or Custom (1).
    RynthTheme,
    /// One of the Custom colours, by its place in the Interface tab's order.
    RynthColour(usize),
    /// The Interface Scale.
    Scale,
    /// The HUD held where it is: off while the HUD Layout window is open.
    HudLock,
    /// The size of a HUD element, by the HUD layout's name.
    HudSize(&'static str),
    /// Low-Power Mode in the background.
    LowPower,
    /// The breadcrumb trail kept and drawn.
    Crumbs,
    /// The metres between the waypoints a recording lays.
    RecordSpacing,
    /// How those marks are drawn.
    Mark(MarkField),
    /// The land a character can't cross, coloured on the ground.
    Land(LandField),
}

/// What a button of the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    ResetColours,
    DockAll,
    MarkCorpse,
    /// Walk to the corpse now, and stop that walk.
    GoToCorpse,
    StopCorpse,
    TidyNow,
    ItemCounts,
    LogFolder,
    /// The Rynth looter's six loot timers back to RynthAi's defaults.
    LootTimers,
    /// Unbox the Coalesced Aetheria carried.
    UnboxNow,
    /// One of the looter's `/ra` words.
    Word(&'static [&'static str]),
    /// Open the Level VIII Scrolls window.
    Scrolls,
    /// Auto-Buff says in chat which buffs it leaves out.
    BuffsLeftOut,
}

/// Where a ported row's value lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    /// One of the RynthAi dashboard's own settings: a range or an Auto-Heal line.
    Setting(Setting),
    Hunt(HuntField),
    /// A feature's switch.
    Feature(BotFeature),
    /// Staying Safe's After a death is Stop.
    StopOnDeath,
    Loot(LootField),
    /// A setting of the engine's, by its name.
    Engine(&'static str, Code),
    /// One of Pyreal's own settings.
    Client(Client),
    /// A button that does something.
    Press(Press),
    /// A button that opens one of Pyreal's windows.
    Open(WindowId),
}

/// The feature whose gate holds the engine setting `key`, where the world gates it.
#[must_use]
pub fn gate_of(key: &str) -> Option<BotFeature> {
    match key.split_once('.')?.0 {
        "heal" => Some(BotFeature::Vitals),
        "buff" => Some(BotFeature::SelfBuff),
        "loot" | "rynth" => Some(BotFeature::Loot),
        "vendor" => Some(BotFeature::VendorTrip),
        "fellow" => Some(BotFeature::Macros),
        _ => None,
    }
}

/// Whose setting the engine setting `key` is.
fn owner(key: &str) -> &'static str {
    match key.split_once('.').map_or(key, |(a, _)| a) {
        "combat" => "Auto-Combat",
        "shape" => "The monster rule for anything else",
        "heal" => "Auto-Heal",
        "buff" => "Auto-Buff",
        "loot" => "Auto-Loot",
        "rynth" => "The Rynth looter",
        "safe" => "Staying Safe",
        "recall" => "Keep Hunting's recalls",
        "hunt" => "Where to Hunt",
        "vendor" => "AutoVendor",
        "trade" => "AutoTrade",
        "fellow" => "Fellowship management",
        "routes" => "Route recording",
        _ => "The engine",
    }
}

impl Bind {
    /// Where the value lives, in words, for the audit.
    #[must_use]
    pub fn says(&self) -> String {
        match self {
            Self::Setting(s) => format!("the dashboard's {}", s.key()),
            Self::Hunt(HuntField::Range) => "Where to Hunt: range".to_owned(),
            Self::Hunt(HuntField::Radius) => "Where to Hunt: radius".to_owned(),
            Self::Hunt(HuntField::Pick) => "Where to Hunt: go for".to_owned(),
            Self::Hunt(HuntField::OnLogin) => "Where to Hunt: on login".to_owned(),
            Self::Hunt(HuntField::Walking(t)) => format!("Where to Hunt: {}", t.says()),
            Self::Feature(f) => format!("the {} switch", f.name()),
            Self::StopOnDeath => "Staying Safe: after a death is Stop".to_owned(),
            Self::Loot(LootField::Chests) => "Auto-Loot: chests".to_owned(),
            Self::Loot(LootField::CombineBags) => "Auto-Loot: combine bags".to_owned(),
            Self::Loot(LootField::Profile) => "Auto-Loot: profile".to_owned(),
            Self::Loot(LootField::Looter) => "Auto-Loot: which looter".to_owned(),
            Self::Engine(key, _) => format!("{} ({key})", owner(key)),
            Self::Client(c) => match c {
                Client::RynthTheme => "RynthSuite's Theme".to_owned(),
                Client::RynthColour(i) => {
                    format!("RynthSuite's Custom color: {}", COLOUR_ROLES[*i])
                }
                Client::Scale => "Pyreal Options: Interface Scale".to_owned(),
                Client::HudLock => "the HUD Layout window".to_owned(),
                Client::HudSize(name) => format!(
                    "HUD Layout: the size of {}",
                    crate::ui::layout::element_title(name)
                ),
                Client::LowPower => "the Low-Power Mode switch".to_owned(),
                Client::Crumbs => "the breadcrumb trail switch".to_owned(),
                Client::RecordSpacing => "the route recorder's spacing".to_owned(),
                Client::Mark(f) => match f {
                    MarkField::Ring => "the navigation marks' ring thickness",
                    MarkField::Line => "the navigation marks' line thickness",
                    MarkField::Labels => "the navigation marks' labels",
                    MarkField::Guide => "the navigation marks' guide line",
                    MarkField::Los => "the line of sight drawn to the combat target",
                    MarkField::LosOthers => "the lines of sight drawn to the other monsters",
                }
                .to_owned(),
                Client::Land(f) => match f {
                    LandField::Terrain => "the land colored where it can't be crossed",
                    LandField::Mesh => "the land colored where it can and can't be crossed",
                    LandField::Floor => "that coloring's walkable ground",
                    LandField::Walls => "that coloring's ground that can't be crossed",
                    LandField::Radius => "that coloring's reach",
                    LandField::Detail => "that coloring's most triangles",
                }
                .to_owned(),
            },
            Self::Press(p) => match p {
                Press::ResetColours => "sets the Custom colors to the color scheme's",
                Press::DockAll => "docks every popped-out panel",
                Press::MarkCorpse => "sets the map's waypoint on your corpse",
                Press::GoToCorpse => "walks to your corpse",
                Press::StopCorpse => "stops the walk to your corpse",
                Press::TidyNow => "tidies the main pack",
                Press::ItemCounts => "turns on Item Counts and opens the inventory",
                Press::LogFolder => "opens the automation log's folder",
                Press::LootTimers => "sets the Rynth looter's loot timers to their defaults",
                Press::UnboxNow => "the Rynth looter unboxes Aetheria",
                Press::Word(_) => "sends the Rynth looter a command",
                Press::BuffsLeftOut => "lists the left out buffs in chat",
                Press::Scrolls => "opens the Level VIII Scrolls window",
            }
            .to_owned(),
            Self::Open(id) => format!("opens the {} window", id.title()),
        }
    }
}

fn whole(n: f64) -> u32 {
    u32::try_from(pyreal_primitives::num::to_i64_f64(n.round()).max(0)).unwrap_or(0)
}

fn number(v: &Val) -> f64 {
    match v {
        Val::Num(n) => *n,
        Val::Bool(b) => f64::from(u8::from(*b)),
        Val::Pick(i) => f64::from(u32::try_from(*i).unwrap_or(0)),
        Val::Text(_) => 0.0,
    }
}

/// The choices the row `id` lists of its own.
fn own_items(port: &Port) -> Vec<String> {
    if !port.items.is_empty() {
        return port.items.iter().map(|s| (*s).to_owned()).collect();
    }
    tabs()
        .iter()
        .flat_map(|t| t.rows.iter())
        .find(|r| r.id == port.id)
        .map_or_else(Vec::new, |r| match r.kind {
            Kind::Combo { items, .. } => items.iter().map(|s| (*s).to_owned()).collect(),
            _ => Vec::new(),
        })
}

/// The Interface Scale's choices: Auto, then the steps the window offers.
fn scale_steps(w: &Windows) -> (Vec<f32>, Vec<String>) {
    let steps = crate::scale::ladder(w.options_page.window);
    let names = std::iter::once("Auto".to_owned())
        .chain(steps.iter().map(|s| crate::scale::label(*s)))
        .collect();
    (steps, names)
}

/// The place of the character's corpse, while one out on the land is on record.
fn corpse_of(w: &Windows, state: &GameState) -> Option<crate::ui::waypoint::Waypoint> {
    w.waypoints.corpse.waypoint(&state.name)
}

/// One of Pyreal's own settings as it is, with its list's choices and why it is held.
struct Read {
    value: Option<Val>,
    items: Option<Vec<String>>,
    held: Option<String>,
}

fn read_client(w: &Windows, state: &GameState, port: &Port, c: Client) -> Read {
    let mut read = Read {
        value: None,
        items: None,
        held: None,
    };
    match c {
        Client::RynthTheme => {
            read.value = Some(Val::Pick(usize::from(w.options_page.rynth_colours.custom)));
        }
        Client::RynthColour(i) => {
            let c = &w.options_page.rynth_colours;
            let colours = match c.custom() {
                Some(own) => *own,
                None => scheme_colours(w),
            };
            read.value = Some(Val::Num(f64::from(colours.all()[i])));
            if !c.custom {
                read.held = Some(SCHEME_SETS.to_owned());
            }
        }
        Client::Scale => {
            let (steps, mut names) = scale_steps(w);
            let at = match w.options_page.scale {
                None => 0,
                Some(chosen) => steps
                    .iter()
                    .position(|s| (s - chosen).abs() < 0.01)
                    .map_or_else(
                        || {
                            names.push(crate::scale::label(chosen));
                            names.len() - 1
                        },
                        |i| i + 1,
                    ),
            };
            read.items = Some(names);
            read.value = Some(Val::Pick(at));
        }
        Client::HudLock => {
            read.value = state
                .in_world
                .then(|| Val::Bool(!w.is_open(WindowId::Layout)));
        }
        Client::HudSize(name) => {
            let size = w.rynth_settings.hud_sizes.get(name).copied().unwrap_or(1.0);
            let mut names = own_items(port);
            let at = if (size - 1.0).abs() < 0.005 {
                HUD_USUAL
            } else {
                HUD_SIZES
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|(_, s)| (**s - size).abs() < 0.005)
                    .map_or_else(
                        || {
                            names.push(format!(
                                "{}%",
                                pyreal_primitives::num::to_i32((size * 100.0).round())
                            ));
                            names.len() - 1
                        },
                        |(i, _)| i,
                    )
            };
            read.items = Some(names);
            read.value = state.in_world.then_some(Val::Pick(at));
            if state.in_world && w.is_open(WindowId::Layout) {
                read.held = Some(LAYOUT_OPEN.to_owned());
            }
        }
        Client::LowPower => {
            read.value = state
                .in_world
                .then(|| Val::Pick(usize::from(w.automation.low_power_switch)));
        }
        Client::Crumbs => {
            read.value = state
                .in_world
                .then_some(Val::Bool(w.navigation.view.crumbs_on));
        }
        Client::RecordSpacing => {
            read.value = state
                .in_world
                .then(|| Val::Num(f64::from(w.navigation.view.spacing_tenths) / 10.0));
        }
        Client::Land(f) => {
            let l = w.options_page.land_view;
            read.value = Some(match f {
                LandField::Terrain => Val::Bool(l.terrain),
                LandField::Mesh => Val::Bool(l.mesh),
                LandField::Floor => Val::Bool(l.floor),
                LandField::Walls => Val::Bool(l.walls),
                LandField::Radius => Val::Num(f64::from(l.radius)),
                LandField::Detail => Val::Num(f64::from(l.detail)),
            });
        }
        Client::Mark(f) => {
            let m = w.options_page.nav_marks;
            read.value = Some(match f {
                MarkField::Ring => Val::Num(f64::from(m.ring)),
                MarkField::Line => Val::Num(f64::from(m.line)),
                MarkField::Labels => Val::Pick(usize::from(m.labels)),
                MarkField::Guide => Val::Bool(m.guide),
                MarkField::Los => Val::Bool(m.los),
                MarkField::LosOthers => Val::Bool(m.los_others),
            });
        }
    }
    read
}

/// Whether a button can be pressed now: its value (none with no character) and why it is held.
fn read_press(w: &Windows, state: &GameState, p: Press) -> Read {
    let needs_character = !matches!(p, Press::ResetColours | Press::DockAll | Press::LogFolder);
    if needs_character && !state.in_world {
        return Read {
            value: None,
            items: None,
            held: None,
        };
    }
    let held = match p {
        Press::ResetColours => {
            (!w.options_page.rynth_colours.custom).then(|| SCHEME_SETS.to_owned())
        }
        Press::DockAll => w
            .popped_open()
            .is_empty()
            .then(|| NOTHING_POPPED.to_owned()),
        Press::MarkCorpse => corpse_of(w, state).is_none().then(|| NO_CORPSE.to_owned()),
        Press::GoToCorpse => {
            if corpse_of(w, state).is_none() {
                Some(NO_CORPSE.to_owned())
            } else if !w.offers_navigate() || !crate::ui::travel::navigate_allowed(state).0 {
                Some(crate::ui::travel::REFUSED.to_owned())
            } else {
                w.navigation.view.dirty.then(|| ROUTE_UNSAVED.to_owned())
            }
        }
        Press::StopCorpse => (!w.navigate_walking()).then(|| NO_CORPSE_WALK.to_owned()),
        Press::TidyNow => state.feature_refusal(tidy::FEATURE),
        Press::ItemCounts => state.feature_refusal(item_counts::FEATURE),
        Press::LootTimers
        | Press::UnboxNow
        | Press::Word(_)
        | Press::Scrolls
        | Press::BuffsLeftOut => None,
        Press::LogFolder => w
            .options_page
            .settings_dir
            .is_none()
            .then(|| NO_FOLDER.to_owned()),
    };
    Read {
        value: Some(Val::Bool(false)),
        items: None,
        held,
    }
}

/// Where `port`'s value lives with the looter picked.
fn bind_now(port: &Port, rynth: bool) -> Bind {
    match port.looter {
        Looter::Instead { key, code, .. } if rynth => Bind::Engine(key, code),
        _ => port.bind,
    }
}

/// What the window shows rows from, this frame.
pub(super) fn data(w: &Windows, state: &GameState) -> Data {
    let a = &w.automation.view;
    let settings = w.rynthai_settings();
    let mut live: HashMap<&'static str, Val> = HashMap::new();
    let mut held: HashMap<&'static str, String> = HashMap::new();
    let mut items: HashMap<&'static str, Vec<String>> = HashMap::new();
    let mut ranges = HashMap::new();
    let mut notes = HashMap::new();
    let rynth = w.rynth_looter();
    for port in ports::PORTS {
        match port.looter {
            Looter::Pyreal(why) if rynth => {
                held.insert(port.id, why.to_owned());
            }
            Looter::Rynth if !rynth && a.loot.is_some() => {
                held.insert(port.id, ONLY_RYNTH.to_owned());
            }
            Looter::Instead { range, note, .. } if rynth => {
                if let Some(range) = range {
                    ranges.insert(port.id, range);
                }
                notes.insert(port.id, note);
            }
            _ => {}
        }
        let bind = bind_now(port, rynth);
        if !port.items.is_empty() {
            items.insert(port.id, own_items(port));
        }
        let gate = |f: BotFeature| {
            let g = feature_gate(state, &a.gate_context, f);
            g.is_refused().then(|| {
                g.sentence()
                    .unwrap_or_else(|| "This world doesn't allow it.".to_owned())
            })
        };
        let value = match bind {
            Bind::Open(_) => continue,
            Bind::Setting(s) => settings
                .iter()
                .find(|(k, _)| *k == s)
                .map(|(_, v)| Val::Num(f64::from(*v))),
            Bind::Hunt(f) if state.in_world => {
                let h = &a.combat.hunt;
                Some(match f {
                    HuntField::Range => Val::Num(f64::from(h.range)),
                    HuntField::Radius => Val::Num(f64::from(h.radius)),
                    HuntField::Pick => Val::Pick(h.pick),
                    HuntField::OnLogin => Val::Bool(h.on_login),
                    HuntField::Walking(
                        t @ (Tune::ClosestWaypoint
                        | Tune::BoostNav
                        | Tune::OpenDoors
                        | Tune::DoorsOnPath
                        | Tune::UnlockDoors),
                    ) => Val::Bool(h.walking[t as usize] > 0),
                    HuntField::Walking(t) => Val::Num(f64::from(h.walking[t as usize]) / 100.0),
                })
            }
            Bind::Hunt(_) => None,
            Bind::Feature(f) => {
                if let Some(why) = gate(f) {
                    held.insert(port.id, why);
                }
                state
                    .in_world
                    .then(|| Val::Bool(a.features.get(&f).is_some_and(|v| v.on)))
            }
            Bind::StopOnDeath => state
                .in_world
                .then_some(Val::Bool(a.combat.safe.choice.after_death == 2)),
            Bind::Loot(f) => a.loot.as_ref().map(|l| match f {
                LootField::Chests => Val::Bool(l.chests),
                LootField::Looter => Val::Pick(usize::from(l.rynth)),
                LootField::CombineBags => Val::Bool(l.combine_bags),
                LootField::Profile => {
                    let mut names = vec!["(none: Keep marks only)".to_owned()];
                    names.extend(l.profiles.iter().cloned());
                    items.insert(port.id, names);
                    Val::Pick(
                        l.profile
                            .as_ref()
                            .and_then(|p| l.profiles.iter().position(|x| x == p))
                            .map_or(0, |i| i + 1),
                    )
                }
            }),
            Bind::Engine(key, code) => {
                if let Some(why) = gate_of(key).and_then(gate) {
                    held.insert(port.id, why);
                }
                a.knobs
                    .get(key)
                    .filter(|_| state.in_world)
                    .and_then(|word| {
                        code.read(word).or_else(|| {
                            // A value set elsewhere that the row has no choice for is listed
                            // after its own, so the row says what is in force.
                            matches!(code, Code::Words(_)).then(|| {
                                let mut names = own_items(port);
                                names.push(if key == "recall.spell" {
                                    format!("Spell {word}")
                                } else {
                                    word.clone()
                                });
                                let at = names.len() - 1;
                                items.insert(port.id, names);
                                Val::Pick(at)
                            })
                        })
                    })
            }
            Bind::Client(c) => {
                let read = read_client(w, state, port, c);
                if let Some(list) = read.items {
                    items.insert(port.id, list);
                }
                if let Some(why) = read.held {
                    held.insert(port.id, why);
                }
                read.value
            }
            Bind::Press(p) => {
                if matches!(p, Press::LootTimers | Press::UnboxNow | Press::Word(_)) {
                    if let Some(why) = gate(BotFeature::Loot) {
                        held.insert(port.id, why);
                    }
                }
                let read = read_press(w, state, p);
                if let Some(why) = read.held {
                    held.insert(port.id, why);
                }
                read.value
            }
        };
        match value {
            Some(v) => {
                live.insert(port.id, v);
            }
            None => {
                held.entry(port.id)
                    .or_insert_with(|| NO_CHARACTER.to_owned());
            }
        }
    }
    Data {
        live,
        held,
        items,
        ranges,
        notes,
        pinned: w.rynthai.state.prefs.pinned.clone(),
    }
}

impl Windows {
    /// A row of the window was set or its button pressed: shown at once, and asked of whatever
    /// keeps the setting. Client settings go into `out`. Also what the tests call.
    pub fn rynth_write(
        &mut self,
        state: &GameState,
        id: &str,
        val: &Val,
        now: f64,
        out: &mut Outcome,
    ) {
        let Some(port) = ports::port_of(id) else {
            return;
        };
        let rynth = self.rynth_looter();
        // A row of the looter not picked changes nothing.
        match port.looter {
            Looter::Pyreal(_) if rynth => return,
            Looter::Rynth if !rynth => return,
            _ => {}
        }
        match bind_now(port, rynth) {
            Bind::Client(c) => self.rynth_client(c, val, now, out),
            Bind::Press(p) => self.rynth_press(p, state, now, out),
            bind => self.rynth_apply(bind, val),
        }
    }

    /// Whether the Rynth looter is the one picked.
    fn rynth_looter(&self) -> bool {
        self.automation.view.loot.as_ref().is_some_and(|l| l.rynth)
    }

    /// Sets the setting `port` is bound to, where a character keeps it.
    fn rynth_apply(&mut self, bind: Bind, val: &Val) {
        let n = number(val);
        #[allow(clippy::cast_possible_truncation)]
        // LINT-OK: a setting well within f32.
        let f = n as f32;
        match bind {
            Bind::Setting(Setting::CorpseRange) => {
                let metres = pyreal_primitives::num::to_i32((f * METRES_PER_YARD).round());
                let metres = u32::try_from(metres.max(1)).unwrap_or(1);
                self.rynth_loot(LootAsk::Range(metres));
            }
            Bind::Setting(
                s @ (Setting::MonsterRange
                | Setting::NavReach
                | Setting::RingRange
                | Setting::Blast),
            ) => self.rynthai_reach(s, f),
            Bind::Setting(s) => self.rynthai_recharge(s, f),
            Bind::Hunt(HuntField::Range) => self.rynthai_hunt(HuntSet::Range(f)),
            Bind::Hunt(HuntField::Radius) => self.rynthai_hunt(HuntSet::Radius(f)),
            Bind::Hunt(HuntField::Pick) => self.rynthai_hunt(HuntSet::Pick(whole(n) as usize)),
            Bind::Hunt(HuntField::OnLogin) => self.rynthai_hunt(HuntSet::OnLogin(n > 0.5)),
            Bind::Hunt(HuntField::Walking(t)) => {
                // A switch is 0 or 1 in the window.
                let hundredths = whole(n * 100.0);
                self.automation.view.combat.hunt.walking[t as usize] = hundredths;
                self.automation
                    .combat_request(CombatRequest::Hunt(HuntAsk::Walking(t, hundredths)));
            }
            Bind::Feature(feature) => {
                let on = n > 0.5;
                self.automation.view.features.entry(feature).or_default().on = on;
                self.automation
                    .request(AutomationRequest::Switch { feature, on });
            }
            Bind::StopOnDeath => {
                let mut c = self.automation.view.combat.safe.choice;
                // Stop is the last way; off goes back to the first unless another was in use.
                c.after_death = if n > 0.5 {
                    2
                } else if c.after_death == 2 {
                    0
                } else {
                    c.after_death
                };
                self.automation.view.combat.safe.choice = c;
                self.automation.combat_request(CombatRequest::StaySafe(c));
            }
            Bind::Loot(LootField::Chests) => self.rynth_loot(LootAsk::Chests(n > 0.5)),
            Bind::Loot(LootField::Looter) => self.rynth_loot(LootAsk::Looter(n > 0.5)),
            Bind::Loot(LootField::CombineBags) => self.rynth_loot(LootAsk::CombineBags(n > 0.5)),
            Bind::Loot(LootField::Profile) => {
                let pick = whole(n) as usize;
                let name = self
                    .automation
                    .view
                    .loot
                    .as_ref()
                    .and_then(|l| pick.checked_sub(1).and_then(|i| l.profiles.get(i).cloned()));
                self.rynth_loot(LootAsk::Profile(name));
            }
            Bind::Engine(key, code) => {
                if let Some(word) = code.write(val) {
                    self.automation.view.knobs.insert(key, word.clone());
                    self.automation.request(AutomationRequest::Knob(key, word));
                }
            }
            Bind::Client(_) | Bind::Press(_) | Bind::Open(_) => {}
        }
    }

    /// One of Pyreal's own settings set from a row.
    fn rynth_client(&mut self, c: Client, val: &Val, now: f64, out: &mut Outcome) {
        let on = number(val) > 0.5;
        let pick = whole(number(val)) as usize;
        match c {
            Client::RynthTheme => {
                let c = &mut self.options_page.rynth_colours;
                c.custom = pick == 1;
                out.settings.push((
                    rynth_colours::THEME_KEY.to_owned(),
                    if c.custom { "custom" } else { "pyreal" }.to_owned(),
                ));
                if c.custom && c.colours.is_none() {
                    let start = scheme_colours(self);
                    self.rynth_colours_set(start, out);
                }
            }
            Client::RynthColour(i) => {
                let had = self.options_page.rynth_colours.colours;
                let mut all = had.unwrap_or_else(|| scheme_colours(self)).all();
                all[i] = whole(number(val)) | 0xFF00_0000;
                if had.is_some() {
                    self.options_page.rynth_colours.colours = Some(Custom::from_all(all));
                    out.settings.push((
                        rynth_colours::COLOUR_KEYS[i].to_owned(),
                        rynth_colours::word(all[i]),
                    ));
                } else {
                    self.rynth_colours_set(Custom::from_all(all), out);
                }
            }
            Client::Scale => {
                let (steps, _) = scale_steps(self);
                let chosen = match pick.checked_sub(1) {
                    None => None,
                    Some(i) => match steps.get(i) {
                        Some(s) => Some(*s),
                        // The size in force that this window does not offer: nothing to change.
                        None => return,
                    },
                };
                self.options_page.scale = chosen;
                let word = chosen.map_or_else(|| "auto".to_owned(), |s| format!("{s:.2}"));
                out.settings.push(("scale".into(), word));
            }
            Client::HudLock => {
                if on {
                    // Locking keeps what was moved, as the window's Save does.
                    self.rynth_settings.hud_asks.push(HudAsk::Keep);
                } else {
                    self.open(WindowId::Layout, now);
                }
            }
            Client::HudSize(name) => {
                if let Some(size) = HUD_SIZES.get(pick) {
                    self.rynth_settings.hud_sizes.insert(name, *size);
                    self.rynth_settings.hud_asks.push(HudAsk::Size(name, *size));
                }
            }
            Client::LowPower => self.automation.set_low_power_switch(pick == 1),
            Client::Crumbs => {
                use crate::ui::panels::navigation::NavRequest;
                self.navigation.view.crumbs_on = on;
                self.automation
                    .combat_request(CombatRequest::Nav(NavRequest::Crumbs(on)));
            }
            Client::RecordSpacing => {
                use crate::ui::panels::navigation::{NavRequest, SPACING};
                let n = number(val);
                if n.is_finite() {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // LINT-OK: clamped to the spacing's tenths.
                    let tenths = ((n * 10.0).round().max(0.0) as u32).clamp(SPACING.0, SPACING.1);
                    self.navigation.view.spacing_tenths = tenths;
                    self.automation
                        .combat_request(CombatRequest::Nav(NavRequest::Spacing(tenths)));
                }
            }
            Client::Land(field) => {
                use crate::land_view::{
                    DETAIL_KEY, FLOOR_KEY, MESH_KEY, RADIUS_KEY, TERRAIN_KEY, WALLS_KEY,
                };
                let n = number(val);
                let (key, value) = match field {
                    LandField::Terrain => (TERRAIN_KEY, on.to_string()),
                    LandField::Mesh => (MESH_KEY, on.to_string()),
                    LandField::Floor => (FLOOR_KEY, on.to_string()),
                    LandField::Walls => (WALLS_KEY, on.to_string()),
                    LandField::Radius => (RADIUS_KEY, draw::shown(n, false)),
                    LandField::Detail => (DETAIL_KEY, draw::shown(n, false)),
                };
                self.options_page.land_view.set(key, &value);
                out.settings.push((key.to_owned(), value));
            }
            Client::Mark(field) => {
                use crate::nav_marks::{
                    GUIDE_KEY, LABELS_KEY, LINE_KEY, LOS_KEY, LOS_OTHERS_KEY, RING_KEY,
                };
                let n = number(val);
                let (key, value) = match field {
                    MarkField::Ring => (RING_KEY, draw::shown(n, false)),
                    MarkField::Line => (LINE_KEY, draw::shown(n, false)),
                    MarkField::Labels => (LABELS_KEY, pick.to_string()),
                    MarkField::Guide => (GUIDE_KEY, on.to_string()),
                    MarkField::Los => (LOS_KEY, on.to_string()),
                    MarkField::LosOthers => (LOS_OTHERS_KEY, on.to_string()),
                };
                self.options_page.nav_marks.set(key, &value);
                out.settings.push((key.to_owned(), value));
            }
        }
    }

    /// The Custom colours set to `colours`, and saved.
    fn rynth_colours_set(&mut self, colours: Custom, out: &mut Outcome) {
        self.options_page.rynth_colours.colours = Some(colours);
        for (key, colour) in rynth_colours::COLOUR_KEYS.iter().zip(colours.all()) {
            out.settings
                .push(((*key).to_owned(), rynth_colours::word(colour)));
        }
    }

    /// A button of the window pressed.
    fn rynth_press(&mut self, p: Press, state: &GameState, now: f64, out: &mut Outcome) {
        if read_press(self, state, p).held.is_some() {
            return;
        }
        match p {
            Press::ResetColours => {
                let start = scheme_colours(self);
                self.rynth_colours_set(start, out);
            }
            Press::DockAll => {
                for id in self.popped_open() {
                    self.dock(id);
                }
            }
            Press::MarkCorpse => {
                if let Some(w) = corpse_of(self, state) {
                    self.waypoints.set(w);
                    self.open(WindowId::Map, now);
                }
            }
            Press::GoToCorpse => {
                if let Some(w) = corpse_of(self, state) {
                    let to = crate::ui::travel::Destination {
                        name: w.label(),
                        ns: w.ns,
                        ew: w.ew,
                    };
                    self.navigate_with(to, state, now, out, true);
                }
            }
            Press::StopCorpse => self.stop_navigate_walk(),
            Press::TidyNow => {
                self.inventory_bag = 0;
                self.tidy_key(state, now, out);
            }
            Press::ItemCounts => {
                if !self.show_item_counts {
                    out.settings.push(("item-counts".into(), "true".into()));
                }
                self.open(WindowId::Inventory, now);
            }
            Press::LootTimers => {
                for (key, value) in TIMER_DEFAULTS {
                    self.automation.view.knobs.insert(key, value.to_owned());
                    self.automation
                        .request(AutomationRequest::Knob(key, value.to_owned()));
                }
            }
            Press::UnboxNow => self.automation_word(&["aetheria", "unbox"]),
            Press::Word(words) => self.automation_word(words),
            Press::BuffsLeftOut => self.automation_word(&["buff", "skipped"]),
            Press::Scrolls => self.open(WindowId::Scribe, now),
            Press::LogFolder => {
                if let Some(dir) = &self.options_page.settings_dir {
                    let dir = dir.join(LOG_FOLDER);
                    let _ = std::fs::create_dir_all(&dir);
                    pyreal_client_runtime::hitch::open_folder(&dir);
                }
            }
        }
    }

    /// An Auto-Loot setting: shown at once, and asked of the run controller.
    fn rynth_loot(&mut self, ask: LootAsk) {
        if let Some(l) = self.automation.view.loot.as_mut() {
            match &ask {
                LootAsk::Chests(b) => l.chests = *b,
                LootAsk::CombineBags(b) => l.combine_bags = *b,
                LootAsk::Range(m) => l.range = *m,
                LootAsk::Profile(p) => l.profile.clone_from(p),
                LootAsk::Looter(r) => l.rynth = *r,
            }
        }
        self.automation.request(AutomationRequest::Loot(ask));
    }
}
