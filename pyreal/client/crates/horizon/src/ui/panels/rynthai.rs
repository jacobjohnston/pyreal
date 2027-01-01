//! The RynthAi window: RynthAi's dashboard ([`pyreal_rynthai_panel`]) as one of the interface's
//! windows, over the run controller.
//!
//! The panel draws and says what the player pressed; this file is its host. It fills the panel's
//! [`View`] from the run controller's view and the game, and turns its [`Request`]s into
//! automation requests, the windows it opens and the settings it changes. What the
//! panel has a control for and Pyreal has nothing behind is left out of the view, so the panel
//! greys it and says so.

use pyreal_automation::rynth_sort::screen::ScreenAsk;
use pyreal_plugin_api::BotFeature;
use pyreal_rynth_oracle::command::Tab;
use pyreal_rynthai_panel as panel;

use panel::{
    FileAct, FileKind, FileRow, FileVerb, Key, NavKind, Request, Run, Setting, Stance, Switch,
    View, Window,
};

use super::automation::combat::Tune;
use super::automation::{
    AutomationRequest, CombatRequest, HuntAsk, LootAsk, MetaRequest, NamedAct, NamedKind, ReachAsk,
    RechargeAsk, RunState, RECHARGE_VITALS,
};
use super::rynth_settings::{Code, Val};

/// A Loaded files row as the automation requests name it.
#[must_use]
pub const fn named_kind(k: FileKind) -> NamedKind {
    match k {
        FileKind::Profile => NamedKind::Profile,
        FileKind::Nav => NamedKind::Nav,
        FileKind::Loot => NamedKind::Loot,
        FileKind::Meta => NamedKind::Meta,
        FileKind::Buffs => NamedKind::Buffs,
        FileKind::Layout => NamedKind::Layout,
    }
}

/// A Loaded files row's file menu: each verb, and why it can't be used when it can't. `in_use`
/// says whether the row has a file in use for the verbs that work on it.
#[must_use]
pub fn file_verbs(k: FileKind, in_use: bool) -> Vec<(FileVerb, Option<String>)> {
    let word = panel::menus::kind_words(k);
    let none = |v: FileVerb| {
        let what = match v {
            FileVerb::Save => "save",
            FileVerb::SaveAs => "save as another",
            FileVerb::Rename => "rename",
            FileVerb::Delete => "move to Deleted",
            _ => "read again",
        };
        Some(match k {
            FileKind::Profile | FileKind::Layout => {
                format!("No {word} is in use to {what}: Save As names one.")
            }
            _ => format!("No {word} is in use to {what}: pick one in its list."),
        })
    };
    let on_file = |v: FileVerb| (v, if in_use { None } else { none(v) });
    let not = |v: FileVerb, why: &str| (v, Some(why.to_owned()));
    match k {
        FileKind::Profile | FileKind::Layout => vec![
            on_file(FileVerb::Save),
            on_file(FileVerb::SaveAs),
            (FileVerb::New, None),
            on_file(FileVerb::Rename),
            on_file(FileVerb::Delete),
            (FileVerb::Folder, None),
            on_file(FileVerb::Reload),
        ],
        FileKind::Nav | FileKind::Loot | FileKind::Meta => {
            let (save, new) = match k {
                FileKind::Nav => (
                    "Routes are kept as they are recorded: there is nothing unsaved.",
                    "Record a route in the Navigation window to make a new one.",
                ),
                FileKind::Loot => (
                    "A loot profile is edited and saved in the Loot Editor.",
                    "A new loot profile is made with New in the Loot Editor.",
                ),
                _ => (
                    "A meta is edited in the Meta window, which saves every change on its own.",
                    "A new meta is made with Save As in the Meta window.",
                ),
            };
            vec![
                not(FileVerb::Save, save),
                on_file(FileVerb::SaveAs),
                not(FileVerb::New, new),
                on_file(FileVerb::Rename),
                on_file(FileVerb::Delete),
                (FileVerb::Folder, None),
                (FileVerb::Reload, None),
            ]
        }
        FileKind::Buffs => {
            let entries = "Buff profiles share a list in character settings. They have no separate files. Pyreal cannot edit them yet.";
            vec![
                not(FileVerb::Save, entries),
                not(FileVerb::SaveAs, entries),
                not(FileVerb::New, entries),
                not(FileVerb::Rename, entries),
                not(FileVerb::Delete, entries),
                (FileVerb::Folder, None),
                (FileVerb::Reload, None),
            ]
        }
    }
}
use super::file_exchange::{FileRequest, Subject};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::Outcome;

/// Metres in a yard: the panel speaks RynthAi's yards, the engine metres.
pub(super) const METRES_PER_YARD: f32 = 0.9144;

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct RynthAiWindow {
    pub state: panel::State,
    /// What an import set of the marks this computer keeps, by RynthAi's names.
    pub imported_marks: Vec<(&'static str, f64)>,
    /// The window's size in layout units, as its panel and drawers want it: [`Windows::geometry_of`].
    pub size: Option<(f32, f32)>,
    /// When the client and the run came up, on the interface's clock.
    started: Option<f64>,
    run_since: Option<f64>,
    /// The view last shown, for tests.
    pub view: View,
    /// The panel's file, once read: [`RynthAiWindow::load_from`].
    path: Option<std::path::PathBuf>,
    /// Popped out: how far its window is to move right, in its pixels, for a drawer that opened
    /// or closed on the left.
    pub(super) popped_shift: f32,
    /// Popped out: the player took hold of its header this frame.
    pub(super) popped_hold: bool,
    /// Popped out: where its open menu or list reaches to, right and down, in layout units.
    pub(super) popped_reach: Option<(f32, f32)>,
    /// Popped out: its screen's left and right edges, in its window's pixels, where known.
    pub(super) popped_screen: Option<(f32, f32)>,
    /// It was last drawn popped out.
    was_popped: bool,
    /// How far down the player put the dashboard.
    pub(super) down: Option<Down>,
}

/// How far down the screen the dashboard was put, and where it was drawn, moved up where it didn't
/// fit there: it goes back once it does, as when it is minimized again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Down {
    put: f32,
    drawn: f32,
}

impl Down {
    /// Where a dashboard now at `y` was put: moved since by something else, that is its place.
    fn of(down: Option<Self>, y: f32) -> f32 {
        down.filter(|d| (d.drawn - y).abs() < 0.5)
            .map_or(y, |d| d.put)
    }
}

/// Whether the dashboard stands in the interface's own window frame, with its title bar. It
/// doesn't: it is RynthAi's compact panel on its own ground, moved by its header, closed by its
/// X, as RynthAi draws it. Set this to `true` for the standard frame round it; nothing else needs
/// to change.
pub const FRAMED: bool = false;

/// The glyph on the title strip of a window RynthSuite draws in its own look; `None` for the
/// windows in the interface's frame.
#[must_use]
pub fn flat_glyph(id: WindowId) -> Option<pyreal_rynthai_panel::glyphs::Glyph> {
    use pyreal_rynthai_panel::glyphs::Glyph;
    Some(match id {
        WindowId::Monsters => Glyph::Skull,
        WindowId::Navigation => Glyph::Footprints,
        WindowId::DungeonMap => Glyph::MapPin,
        WindowId::DungeonAtlas => Glyph::Stairs,
        WindowId::Items => Glyph::Backpack,
        WindowId::LootEditor => Glyph::TreasureChest,
        WindowId::RynthSettings => Glyph::Gear,
        WindowId::CommandButtons => Glyph::SquaresFour,
        WindowId::TimedCommands => Glyph::Hourglass,
        WindowId::ActiveGear => Glyph::Battery,
        WindowId::DirtyFighting => Glyph::Sword,
        WindowId::Camp => Glyph::Pin,
        WindowId::Crafting => Glyph::Flask,
        WindowId::TradeShop => Glyph::Coins,
        WindowId::RynthSort => Glyph::SortAscending,
        WindowId::RynthVision => Glyph::MapTrifold,
        WindowId::RynthOracle => Glyph::Scroll,
        WindowId::QuestTimers | WindowId::VoidTimers => Glyph::Hourglass,
        WindowId::FindFeature => Glyph::Magnifier,
        WindowId::GlobalInventory => Glyph::Globe,
        WindowId::Translate => Glyph::TextAa,
        WindowId::Meta | WindowId::MetaRule | WindowId::Lua => Glyph::FileCode,
        _ => return None,
    })
}

/// The setting of the looter's Loot Mode.
const LOOT_MODE: &str = "rynth.loot_mode";

/// The setting of the looter's corpse range, in yards.
const CORPSE_RANGE: &str = "rynth.range_max_yards";

/// Whether window `id` is drawn at the dashboard's Size, its frame and its size with it.
#[must_use]
pub const fn follows_size(id: WindowId) -> bool {
    matches!(
        id,
        WindowId::Monsters
            | WindowId::Navigation
            | WindowId::DungeonMap
            | WindowId::DungeonAtlas
            | WindowId::Items
            | WindowId::LootEditor
            | WindowId::RynthSettings
            | WindowId::CommandButtons
            | WindowId::TimedCommands
            | WindowId::ActiveGear
            | WindowId::DirtyFighting
            | WindowId::Camp
            | WindowId::Crafting
            | WindowId::TradeShop
            | WindowId::RynthSort
            | WindowId::RynthVision
            | WindowId::RynthOracle
            | WindowId::QuestTimers
            | WindowId::VoidTimers
            | WindowId::FindFeature
            | WindowId::GlobalInventory
            | WindowId::Translate
            | WindowId::Meta
            | WindowId::MetaRule
            | WindowId::Lua
    )
}

/// The panel's file in the settings folder.
pub const FILE: &str = "rynthai-panel.txt";

impl RynthAiWindow {
    /// Reads the panel's prefs from the settings folder `dir`, once.
    pub fn load_from(&mut self, dir: Option<&std::path::Path>) {
        let Some(dir) = dir else {
            return;
        };
        if self.path.is_some() {
            return;
        }
        let path = dir.join(FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            self.state.prefs = panel::Prefs::from_text(&text);
        }
        self.path = Some(path);
    }

    /// The panel's prefs by their names in its file, for a named layout.
    #[must_use]
    pub fn prefs_lines(&self) -> std::collections::BTreeMap<String, String> {
        self.state
            .prefs
            .to_text()
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
            .collect()
    }

    /// Put in force the prefs a named layout keeps (those it doesn't name stay as they are), and
    /// keep them in the panel's file.
    pub fn set_prefs_lines(&mut self, lines: &std::collections::BTreeMap<String, String>) {
        if lines.is_empty() {
            return;
        }
        let mut now = self.prefs_lines();
        for (k, v) in lines {
            // A layout named before the bar was shown or hidden says nothing of it.
            if k == "bar" && v.is_empty() {
                continue;
            }
            if now.contains_key(k) {
                now.insert(k.clone(), v.clone());
            }
        }
        let text: String = now.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        self.state.prefs = panel::Prefs::from_text(&text);
        self.save();
    }

    /// Writes the panel's prefs back, where they were read from.
    pub(super) fn save(&self) {
        if let Some(path) = &self.path {
            if let Err(e) = std::fs::write(path, self.state.prefs.to_text()) {
                tracing::warn!("the RynthAi panel's settings weren't saved: {e}");
            }
        }
    }
}

/// The interface window a panel window opens.
const fn place(w: Window) -> Option<WindowId> {
    Some(match w {
        Window::Monsters => WindowId::Monsters,
        Window::Routes => WindowId::Navigation,
        Window::LootRules => WindowId::LootEditor,
        Window::CommandButtons => WindowId::CommandButtons,
        Window::TimedCommands => WindowId::TimedCommands,
        Window::ActiveGear => WindowId::ActiveGear,
        Window::DirtyFighting => WindowId::DirtyFighting,
        Window::Camp => WindowId::Camp,
        Window::Crafting => WindowId::Crafting,
        Window::TradeShop => WindowId::TradeShop,
        Window::RynthSort => WindowId::RynthSort,
        Window::RynthVision => WindowId::RynthVision,
        Window::FindFeature => WindowId::FindFeature,
        Window::GlobalInventory => WindowId::GlobalInventory,
        Window::Translate => WindowId::Translate,
        Window::DreamWeave => WindowId::DreamWeave,
        Window::Settings => WindowId::RynthSettings,
        Window::DungeonMap => WindowId::DungeonMap,
        Window::DungeonAtlas => WindowId::DungeonAtlas,
        Window::WorldMap => WindowId::Map,
        Window::Inventory => WindowId::Inventory,
        Window::Items | Window::Pets => WindowId::Items,
        Window::Character | Window::Quests | Window::Fellowship => WindowId::RynthOracle,
        Window::Skills => WindowId::Character,
        Window::Spells => WindowId::Actions,
        Window::QuestTimers => WindowId::QuestTimers,
        Window::Buffing => WindowId::RynthSettings,
        Window::ReportProblem => WindowId::BugReport,
        // RynthSuite's Meta panel.
        Window::Meta => WindowId::Meta,
        // The four on the HUD are answered apart (`rynthai_has`).
        Window::ExperienceTracker | Window::ItemCounts | Window::DayNight | Window::Bar => {
            return None;
        }
        Window::Lua => WindowId::Lua,
    })
}

const ALL_WINDOWS: [Window; 37] = [
    Window::Monsters,
    Window::Buffing,
    Window::Routes,
    Window::LootRules,
    Window::Meta,
    Window::Settings,
    Window::DungeonMap,
    Window::DungeonAtlas,
    Window::WorldMap,
    Window::Inventory,
    Window::Items,
    Window::Character,
    Window::Lua,
    Window::Spells,
    Window::Quests,
    Window::Fellowship,
    Window::Skills,
    Window::ItemCounts,
    Window::ReportProblem,
    Window::CommandButtons,
    Window::TimedCommands,
    Window::ActiveGear,
    Window::Crafting,
    Window::FindFeature,
    Window::GlobalInventory,
    Window::Translate,
    Window::TradeShop,
    Window::RynthSort,
    Window::RynthVision,
    Window::ExperienceTracker,
    Window::DayNight,
    Window::Bar,
    Window::QuestTimers,
    Window::DirtyFighting,
    Window::Camp,
    Window::Pets,
    Window::DreamWeave,
];

/// The feature behind each of the panel's keys that has one.
const fn feature(key: Key) -> Option<BotFeature> {
    Some(match key {
        Key::Combat => BotFeature::Combat,
        Key::Buffing => BotFeature::SelfBuff,
        Key::Navigation => BotFeature::CombatRoute,
        Key::Looting => BotFeature::Loot,
        Key::Hunt => BotFeature::CombatRoam,
        Key::Meta | Key::Sort | Key::Patrol | Key::Camp => return None,
    })
}

/// The Recharge drawer's lines, and each one's name in the character's file.
const RECHARGE_LINES: [(Setting, &str); 14] = [
    (Setting::HealAt, "health_below"),
    (Setting::EmergencyHealAt, "health_emergency_below"),
    (Setting::StaminaToHealthAt, "stamina_to_health_below"),
    (Setting::StaminaToHealthStamina, "stamina_to_health_stamina"),
    (Setting::RestamAt, "stamina_below"),
    (Setting::RestamTo, "restam_to"),
    (Setting::GetManaAt, "mana_below"),
    (Setting::TopHp, "health_idle_below"),
    (Setting::TopStam, "stamina_idle_below"),
    (Setting::TopMana, "mana_idle_below"),
    (Setting::HealOthers, "health_others_below"),
    (Setting::RestamOthers, "stamina_others_below"),
    (Setting::InfuseOthers, "mana_others_below"),
    (Setting::RecoveryRetry, RECOVERY_RETRY),
];

/// The Recharge drawer's one line in milliseconds, not a percent.
const RECOVERY_RETRY: &str = "recovery_retry_ms";

/// The first line of the route list, which follows no route.
const NO_ROUTE: &str = "(none)";
/// Why the Navigation key is greyed while no route is chosen.
pub const NO_ROUTE_CHOSEN: &str =
    "No route is chosen. Pick one in the route list, or save one in the Navigation window.";

/// Why the dashboard can't pop out while Allow Window Pop-Outs is off.
const NO_POP_OUTS: &str =
    "Allow Window Pop-Outs is off. It is on the Interface tab of the Settings.";
/// Why it can't on a system Pyreal has no popped-out windows on.
const NO_POP_OUT_HERE: &str = "Pyreal doesn't pop windows out on this system yet.";

/// What the route list shows while a dungeon patrol runs in a route's place.
const PATROL_ROW: &str = "Dungeon patrol";

/// What it shows while a dungeon explore, which the Patrol key starts with Explore chosen, runs.
const EXPLORE_ROW: &str = "Dungeon explore";

/// The Patrol drawer's and the Options menu's settings that are engine settings, as the Settings
/// window binds them: each one's key and how its value is written.
const KNOB_SETTINGS: [(Setting, &str, Code); 6] = [
    (Setting::ApproachRange, "combat.approach", Code::Num),
    (Setting::AvoidHazards, "hunt.avoid_floors", Code::Flag),
    (Setting::DistanceFromWalls, "hunt.wall_metres", Code::Num),
    (Setting::FightSelected, "combat.selected_first", Code::Flag),
    (Setting::DebuffAll, "combat.debuff_all", Code::Flag),
    (Setting::DirtyFighting, "combat.dirty_fighting", Code::Flag),
];

/// The Patrol drawer's settings that Where to Hunt has.
const PATROL_TUNES: [(Setting, Tune); 4] = [
    (Setting::Coverage, Tune::Coverage),
    (Setting::SightDistance, Tune::Sight),
    (Setting::SkipDeadEnds, Tune::DeadEnds),
    (Setting::WalkIntoRooms, Tune::LookIn),
];

/// The Recharge drawer's Replenish boxes, ticked while a vital isn't held, in [`RECHARGE_VITALS`]'
/// order.
const RECHARGE_HOLDS: [(Setting, &str); 3] = [
    (Setting::ReplenishHealth, RECHARGE_VITALS[0]),
    (Setting::ReplenishStamina, RECHARGE_VITALS[1]),
    (Setting::ReplenishMana, RECHARGE_VITALS[2]),
];

/// What the target bar shows: the monster being fought, or else what the player has selected.
fn target_bar(a: &super::automation::AutomationView, state: &GameState) -> Option<panel::Target> {
    let selected = state.target.as_ref();
    if let Some((id, name, percent)) = &a.combat.fought {
        return Some(panel::Target {
            name: name.clone(),
            health: selected
                .filter(|t| t.id.0 == *id)
                .and_then(|t| t.health)
                .or_else(|| percent.map(|p| f32::from(p) / 100.0)),
            fought: true,
        });
    }
    selected.map(|t| panel::Target {
        name: t.name.clone(),
        health: crate::ui::hud::target_health(t).map(|(h, _)| h),
        fought: false,
    })
}

/// Where the dashboard itself lies in its window, in screen pixels from the window's top left
/// corner, as last drawn: `(x, y, width, height)`. Its drawers lie round it. Before it is first
/// drawn, nothing.
#[must_use]
pub fn keep(state: &panel::State) -> Option<(f32, f32, f32, f32)> {
    let (w, h) = state.dash_size;
    (w > 0.0 && h > 0.0).then_some((state.dash_left, 0.0, w, h))
}

/// The dashboard's own window, bare: no frame and no title bar, only its place on the screen. It
/// moves while its grab holds (taken by the panel's header), fades in as the interface's windows
/// do, and is a surface and a layer of the pad's focus as they are.
///
/// The dashboard (`keep`, [`keep`]) and its drawers stay on the screen, and opening a drawer never moves
/// it unless the drawer needs the room. `saved` is where the dashboard was left, and `down` how far
/// down the player put it.
#[allow(clippy::too_many_arguments)]
pub(super) fn bare_window(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    s: &mut pyreal_ui_kit::widgets::WindowState,
    size: (f32, f32),
    default_pos: (f32, f32),
    saved: Option<(i32, i32)>,
    keep: Option<(f32, f32, f32, f32)>,
    down: &mut Option<Down>,
) -> pyreal_ui_kit::widgets::WindowOut {
    p.surface();
    let k = p.scale;
    let (w, h) = (size.0 * k, size.1 * k);
    let (kx, ky, kw, kh) = keep.unwrap_or((0.0, 0.0, w, h));
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a place on the screen.
    let saved = saved.map(|(x, y)| (x as f32 - kx, y as f32 - ky));
    let (mut x, mut y) = s.pos.or(saved).unwrap_or(default_pos);
    let mut put = Down::of(*down, y);
    y = put;
    if let Some((gx, gy)) = s.grab {
        if ctx.input.down[0] {
            x = ctx.input.mouse.0 - gx;
            y = ctx.input.mouse.1 - gy;
            ctx.input.captured = true;
        } else {
            s.grab = None;
        }
    }
    // Whatever the scale, the dashboard stays on the screen, once drawn and its size known.
    if keep.is_some() {
        x = if w <= p.screen.0 {
            x.clamp(0.0, p.screen.0 - w)
        } else {
            x.min(p.screen.0 - kw - kx).max(-kx)
        };
        y = if kh < p.screen.1 {
            y.clamp(-ky, p.screen.1 - kh - ky)
        } else {
            -ky
        };
    }
    if s.grab.is_some() {
        put = y;
    }
    *down = Some(Down { put, drawn: y });
    s.pos = Some((x, y));
    let rect = Rect::new(x, y, w, h);
    ctx.input
        .nav
        .layer(rect, "RynthAi", pyreal_ui_kit::nav::PanelKind::Window);
    pyreal_ui_kit::widgets::WindowOut {
        body: rect,
        rect,
        closed: false,
        minimize: false,
        pop_out: false,
        pop_out_at: None,
        title_doubled: false,
    }
}

/// Whether Start goes on with a run automation stopped itself.
fn waits(a: &super::automation::AutomationView) -> bool {
    a.meta_waits || !a.waiting.is_empty()
}

impl Windows {
    /// What the panel is shown this frame.
    pub(crate) fn rynthai_view(&mut self, state: &GameState, now: f64) -> View {
        let started = *self.rynthai.started.get_or_insert(now);
        let a = &self.automation.view;
        let on = |f: BotFeature| a.features.get(&f).is_some_and(|v| v.on);
        let switch = |f: BotFeature| -> Switch {
            let g = super::automation::feature_gate(state, &a.gate_context, f);
            let held = a
                .features
                .get(&f)
                .and_then(|v| v.held.then(|| v.holder.clone()));
            Switch {
                on: on(f) || a.waiting.contains(&f),
                not: if g.is_refused() {
                    g.sentence()
                        .or_else(|| Some("Blocked by the server.".to_owned()))
                } else {
                    held.map(|h| {
                        format!(
                            "{} runs it: it is held until that lets go.",
                            h.unwrap_or_else(|| "A plugin".to_owned())
                        )
                    })
                },
            }
        };
        let run = match a.run {
            RunState::Off => Run::Off,
            RunState::Running => Run::Running,
            RunState::HeldByControls | RunState::HeldAway => Run::Held,
            RunState::Paused => Run::Paused,
            RunState::Stopped => Run::Stopped,
        };
        if run.runs() {
            self.rynthai.run_since.get_or_insert(now);
        } else {
            self.rynthai.run_since = None;
        }
        // The activity the controller gave the turn, as RynthAi's dashboard shows its arbiter's
        // `BotAction`: decided again with every choice, nothing when no activity wants it.
        let acting = a.turn.clone();
        let metas = a.metas.as_ref();
        let meta_state = metas
            .and_then(|m| m.states.iter().find(|s| s.now).map(|s| s.name.clone()))
            .unwrap_or_else(|| "Default".to_owned());
        let meta = metas.map_or_else(
            || Switch::not("No character in the world."),
            |m| Switch {
                on: m.on || a.meta_waits,
                not: m
                    .chosen
                    .is_none()
                    .then(|| "No meta is chosen: pick one in Loaded files.".to_owned()),
            },
        );
        let hunt = &a.combat.hunt;
        let route_line = hunt.route_line.to_lowercase();
        let patrolling = a.combat.hunt.patrol && on(BotFeature::CombatRoute);
        // The cell the character stands in, when it is an inside one.
        let indoors = state.cell.filter(|c| c & 0xFFFF >= 0x100);
        // The patrol is walked as a route: said first.
        let nav_kind = if patrolling {
            NavKind::Patrol
        } else if on(BotFeature::CombatRoute) {
            if route_line.contains("back and forth") {
                NavKind::Linear
            } else if route_line.contains("once") {
                NavKind::Once
            } else {
                NavKind::Circular
            }
        } else if on(BotFeature::Follow) {
            NavKind::Follow
        } else if on(BotFeature::CombatRoam) {
            NavKind::Hunt
        } else {
            NavKind::None
        };
        let stance = match state.combat_mode {
            4 => Stance::Missile,
            8 => Stance::Magic,
            _ => Stance::Melee,
        };
        let has: Vec<Window> = ALL_WINDOWS
            .into_iter()
            .filter(|w| self.rynthai_has(state, *w))
            .collect();
        let open: Vec<Window> = ALL_WINDOWS
            .into_iter()
            .filter(|w| match w {
                Window::ExperienceTracker => self.xp_tracker.on,
                Window::DayNight => self.day_night_shown(),
                Window::Bar => self.rynth_bar_shown(),
                Window::Character => self.oracle_shows(Tab::Character),
                Window::Fellowship => self.oracle_shows(Tab::Fellowship),
                _ => place(*w).is_some_and(|id| self.is_open(id)),
            })
            .collect();
        let mut files = Vec::new();
        for (kind, named) in [
            (FileKind::Profile, &a.profiles),
            (FileKind::Layout, &a.layouts),
        ] {
            if let Some(r) = named {
                let chosen = r
                    .chosen
                    .as_ref()
                    .and_then(|c| r.items.iter().position(|x| x.eq_ignore_ascii_case(c)));
                let mut verbs = file_verbs(kind, chosen.is_some());
                if kind == FileKind::Profile {
                    let why = (!self.exchange.can_browse)
                        .then(|| "File selection is unavailable on this system.".to_owned());
                    verbs.push((FileVerb::Import, why));
                }
                files.push((
                    kind,
                    FileRow {
                        items: r.items.clone(),
                        chosen,
                        not: None,
                        verbs,
                    },
                ));
            }
        }
        if let Some(l) = &a.loot {
            let chosen = l
                .profile
                .as_ref()
                .and_then(|p| l.profiles.iter().position(|x| x == p));
            files.push((
                FileKind::Loot,
                FileRow {
                    items: l.profiles.clone(),
                    chosen,
                    not: None,
                    verbs: file_verbs(FileKind::Loot, chosen.is_some()),
                },
            ));
        }
        if let Some(m) = metas {
            let chosen = m
                .chosen
                .as_ref()
                .and_then(|c| m.files.iter().position(|(f, _, _)| f == c));
            let mut verbs = file_verbs(FileKind::Meta, chosen.is_some());
            if m.folder.is_none() {
                verbs.retain(|(v, _)| *v != FileVerb::Folder);
            }
            files.push((
                FileKind::Meta,
                FileRow {
                    items: m.files.iter().map(|(f, _, _)| f.clone()).collect(),
                    chosen,
                    not: None,
                    verbs,
                },
            ));
        }
        if state.in_world {
            let mut items = vec![NO_ROUTE.to_owned()];
            items.extend(hunt.routes.iter().cloned());
            let chosen = if patrolling {
                let row = if route_line.starts_with("dungeon explore") {
                    EXPLORE_ROW
                } else {
                    PATROL_ROW
                };
                items.push(row.to_owned());
                Some(items.len() - 1)
            } else {
                hunt.route.map(|i| i + 1)
            };
            files.push((
                FileKind::Nav,
                FileRow {
                    items,
                    chosen,
                    not: hunt.meta_says.clone(),
                    verbs: file_verbs(FileKind::Nav, hunt.route.is_some() && !patrolling),
                },
            ));
        }
        let mut settings = self.rynthai_settings();
        if state.in_world {
            let on = self.automation.low_power_switch;
            settings.push((Setting::LowPowerBackground, f32::from(u8::from(on))));
        }
        if let Some(b) = &a.buffs {
            files.push((
                FileKind::Buffs,
                FileRow {
                    items: b.profiles.clone(),
                    chosen: b
                        .profiles
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(&b.chosen)),
                    not: None,
                    verbs: file_verbs(FileKind::Buffs, true),
                },
            ));
        }
        let rates = self.session_rates(state, now);
        let remote = panel::Remote {
            stats: rates.as_ref().map_or_else(Vec::new, |r| {
                use crate::ui::session_rates::short;
                let per = |v: Option<f64>| v.map_or_else(|| "--".to_owned(), short);
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: numbers shown.
                let lum5 = short(r.luminance_recent as f64);
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: numbers shown.
                let pass = short(r.shared_xp as f64);
                vec![
                    ("Time".to_owned(), panel::dash::clock(r.elapsed)),
                    ("XP/h".to_owned(), per(r.xp_per_hour)),
                    ("Lum/h".to_owned(), per(r.luminance_per_hour)),
                    ("Lum 5m".to_owned(), lum5),
                    ("Pass-up".to_owned(), pass),
                    ("Kills/h".to_owned(), per(r.kills_per_hour)),
                ]
            }),
            can_reset: rates.is_some(),
            target: state.target.as_ref().map(|t| (t.name.clone(), None)),
            pet: pet_name(a.pet.as_ref()),
            pet_note: pet_note(a.pet.as_ref()),
            pet_summon: a.pet.as_ref().filter(|_| state.in_world).map(|p| p.summon),
            translate: Some(self.translate.remote()),
        };
        // The looter's Loot Mode, for the star by the loot profile.
        let loot_rares = a.loot.as_ref().map(|_| Switch {
            on: a.knobs.get(LOOT_MODE).is_some_and(|v| v == "rares"),
            not: switch(BotFeature::Loot).not,
        });
        View {
            script_windows: self.lua.windows.clone(),
            colours: self.options_page.rynth_colours.custom().copied(),
            in_world: state.in_world,
            run,
            // With nothing on, Run starts Auto-Heal alone: the bot runs, healing and recharging
            // items, with none of the keys on.
            run_not: match a.run {
                RunState::Off | RunState::Stopped if !waits(a) => switch(BotFeature::Vitals).not,
                _ => None,
            },
            run_line: a.run_line.clone(),
            acting,
            combat: switch(BotFeature::Combat),
            buffing: switch(BotFeature::SelfBuff),
            navigation: {
                let mut nav = switch(BotFeature::CombatRoute);
                // Turned on with no route it would walk nothing; while on it can still go off.
                if !nav.on && nav.not.is_none() && !hunt.has_route && hunt.meta_says.is_none() {
                    nav.not = Some(if hunt.route.is_some() {
                        hunt.route_line.clone()
                    } else {
                        NO_ROUTE_CHOSEN.to_owned()
                    });
                }
                nav
            },
            looting: switch(BotFeature::Loot),
            meta,
            sort: Some(Switch {
                on: a.auto_sort,
                not: state.feature_refusal(super::sort::FEATURE),
            }),
            sorting: a.sort_moving,
            hunt: {
                let mut hunt = switch(BotFeature::CombatRoam);
                // In a dungeon the Hunt key is the Patrol key: on while the patrol runs.
                hunt.on = if patrolling {
                    state.in_dungeon
                } else {
                    hunt.on
                };
                if state.in_dungeon && hunt.not.is_none() {
                    hunt.not = switch(BotFeature::CombatRoute).not;
                }
                hunt
            },
            patrol_start: {
                let mut start = switch(BotFeature::CombatRoute);
                start.on = patrolling;
                if !patrolling && indoors.is_none() {
                    start.not = start
                        .not
                        .or_else(|| Some("You're not in a dungeon.".to_owned()));
                }
                start
            },
            camp: {
                let mut camp = switch(BotFeature::CombatRoute);
                camp.on = a.camp.as_ref().is_some_and(|c| c.on);
                // One waiting for its dungeon again after a death can still go off.
                if !camp.on && !state.in_dungeon {
                    camp.not = camp
                        .not
                        .or_else(|| Some("You're not in a dungeon.".to_owned()));
                }
                camp
            },
            stance,
            nav_kind,
            nav_priority: false,
            loot_priority: false,
            meta_loaded: metas.is_some_and(|m| m.chosen.is_some()),
            meta_state,
            open,
            has,
            version: format!("Pyreal {}", env!("CARGO_PKG_VERSION")),
            run_since: self.rynthai.run_since,
            client_since: started,
            files,
            loot_rares,
            settings,
            remote,
            patrol: panel::Patrol {
                dungeon: indoors.map(|c| format!("{:04X}", c >> 16)),
                routes: hunt.routes.clone(),
            },
            vitals: [state.health, state.stamina, state.mana].map(|v| (v.current, v.max)),
            target: target_bar(a, state),
            selected: state.target.as_ref().map(|t| t.name.clone()),
            hunt_window: self.hunt_window(state),
            pop_out: self.rynthai_pop_out(),
            unported: self.rynth_unported.0,
        }
    }

    /// Whether the dashboard is out in a window of its own, or why it can't be.
    fn rynthai_pop_out(&self) -> Switch {
        if self.can_pop_out(WindowId::RynthAi) {
            Switch::on(self.is_popped(WindowId::RynthAi))
        } else if self.options_page.popouts_host {
            Switch::not(NO_POP_OUTS)
        } else {
            Switch::not(NO_POP_OUT_HERE)
        }
    }

    /// Whether the panel's window `w` has something behind it now.
    fn rynthai_has(&self, state: &GameState, w: Window) -> bool {
        match w {
            Window::ItemCounts => {
                state.in_world && state.allows_feature(super::item_counts::FEATURE)
            }
            Window::ExperienceTracker => {
                state.in_world && state.allows_feature(crate::ui::session_rates::FEATURE)
            }
            Window::DayNight | Window::Bar => state.in_world,
            // Only on DreamWeave, while Show DreamWeave Interface is on.
            Window::DreamWeave => state.in_world && self.dreamweave_shown(state),
            _ => place(w).is_some_and(|id| self.offers(id)),
        }
    }

    /// The settings the RynthAi panel's drawers hold, in its units: ranges in yards and
    /// percents, as the engine has them now. The Settings window reads the same values.
    pub(super) fn rynthai_settings(&self) -> Vec<(Setting, f32)> {
        let a = &self.automation.view;
        let mut settings = Vec::new();
        if let Some(r) = a.combat.reach {
            // Combat and nav ranges are metres in RynthAi too, though it calls them yards.
            let shown = |v: u32| f32::from(u16::try_from(v).unwrap_or(u16::MAX));
            settings.push((Setting::MonsterRange, shown(r.monster)));
            settings.push((Setting::NavReach, shown(r.nav_tenths) / 10.0));
            settings.push((Setting::RingRange, shown(r.ring)));
            settings.push((Setting::Blast, shown(r.blast)));
        }
        // The looter keeps its corpse range in yards, as RynthAi does.
        if let Some(yards) = a
            .knobs
            .get(CORPSE_RANGE)
            .and_then(|v| v.trim().parse::<f32>().ok())
        {
            settings.push((Setting::CorpseRange, yards));
        }
        if let Some(r) = &a.recharge {
            for (s, key) in RECHARGE_LINES {
                if let Some((_, v)) = r.lines.iter().find(|(k, _)| *k == key) {
                    #[allow(clippy::cast_precision_loss)]
                    // LINT-OK: a percent.
                    settings.push((s, *v as f32));
                }
            }
            for (s, held) in RECHARGE_HOLDS.into_iter().zip(r.held) {
                settings.push((s.0, if held { 0.0 } else { 1.0 }));
            }
            settings.push((
                Setting::FailsafeRecall,
                if r.failsafe_recall { 1.0 } else { 0.0 },
            ));
        }
        let walking = a.combat.hunt.walking;
        for (s, tune) in PATROL_TUNES {
            let Some(v) = Tune::ALL
                .iter()
                .position(|t| *t == tune)
                .map(|i| walking[i])
            else {
                continue;
            };
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: hundredths of a setting in the hundreds at most.
            settings.push((s, v as f32 / 100.0));
        }
        for (s, key, code) in KNOB_SETTINGS {
            #[allow(clippy::cast_possible_truncation)]
            // LINT-OK: a setting well within f32.
            let v = match a.knobs.get(key).and_then(|w| code.read(w)) {
                Some(Val::Bool(on)) => f32::from(u8::from(on)),
                Some(Val::Num(n)) => n as f32,
                _ => continue,
            };
            settings.push((s, v));
        }
        settings
    }

    /// The Outdoor Hunt window's status and settings, from Where to Hunt and the hunt's row.
    fn hunt_window(&self, state: &GameState) -> panel::HuntWindow {
        let a = &self.automation.view;
        let hunt = &a.combat.hunt;
        let row = a.features.get(&BotFeature::CombatRoam);
        let doing = row.and_then(|r| r.doing.clone()).unwrap_or_default();
        let lower = doing.to_lowercase();
        // In a dungeon the Dungeon Patrol hunts, and the window says so while it runs.
        let patrols = state.in_dungeon && self.patrolling();
        // RynthAi's four lines, from what the hunt says it does.
        let status = if patrols {
            "Dungeon Patrol is active in this dungeon."
        } else if lower.starts_with("walking to") {
            "Walking to a monster."
        } else if lower.contains("roaming") || lower.contains("patrolling") {
            "Roaming the area for monsters."
        } else if lower.contains("out of") {
            "Walking back out of a building."
        } else {
            "Waiting for a monster in range."
        };
        let note = row
            .filter(|_| !patrols)
            .and_then(|r| r.problem.clone().or_else(|| r.notes.last().cloned()));
        let unattended = a.features.get(&BotFeature::CombatUnattended);
        let away_gate =
            super::automation::feature_gate(state, &a.gate_context, BotFeature::CombatUnattended);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: metres within 2000.
        let yards = |m: u32| m as f32;
        panel::HuntWindow {
            status: status.to_owned(),
            note,
            // Hunting metres are RynthAi's yards (its nav and hunt measure in metres too).
            range: state.in_world.then_some(yards(hunt.range)),
            radius: state.in_world.then_some(yards(hunt.radius)),
            roam: state.in_world.then_some(hunt.roam),
            pick: state.in_world.then_some(hunt.pick),
            on_login: Switch {
                on: hunt.on_login,
                not: None,
            },
            after_death: Switch {
                on: unattended.is_some_and(|u| u.on),
                not: if away_gate.is_refused() {
                    away_gate
                        .sentence()
                        .or_else(|| Some("Blocked by the server.".to_owned()))
                } else {
                    None
                },
            },
        }
    }

    /// The dashboard, its tabs and its open drawers on the game's window, as last drawn.
    pub(super) fn dashboard_parts(&self) -> Vec<Rect> {
        let s = &self.rynthai.state;
        let Some((x, y)) = self.states.get(&WindowId::RynthAi).and_then(|w| w.pos) else {
            return Vec::new();
        };
        s.parts
            .iter()
            .map(|r| Rect::new(x + s.dash_left + r.x, y + r.y, r.w, r.h))
            .collect()
    }

    /// The RynthAi window's body.
    pub(super) fn rynthai_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let view = self.rynthai_view(state, ctx.time);
        let popped = self.is_popped(WindowId::RynthAi);
        // Drawn first, or first in the other window, its drawers are laid out anew there.
        let fresh = self.rynthai.state.dash_size.0 <= 0.0 || popped != self.rynthai.was_popped;
        if popped != self.rynthai.was_popped {
            self.rynthai.state.placed();
        }
        self.rynthai.was_popped = popped;
        self.rynthai.state.own_window = popped;
        if !popped {
            self.rynthai.popped_reach = None;
        }
        self.rynthai.state.screen = if popped {
            self.rynthai.popped_screen
        } else {
            Some((0.0, p.screen.0))
        };
        let o = panel::frame(p, ctx, body, &view, &mut self.rynthai.state);
        self.rynthai.view = view;
        // Its ground takes the pointer from the world, as any window's does.
        if self.dashboard_parts().iter().any(|r| ctx.input.hover(r)) {
            ctx.hot = true;
        }
        if let Some((w, h)) = self.rynthai.state.body {
            self.rynthai.size = Some(if FRAMED {
                pyreal_ui_kit::widgets::window_size_for(p, (w, h))
            } else {
                (w, h)
            });
        }
        let mut save = o.prefs_changed;
        if let Some(s) = self.states.get_mut(&WindowId::RynthAi) {
            // Locked, the player can't move it; a drawer opening on the left moves the window
            // left, so the dashboard itself stays where it was.
            if self.rynthai.state.prefs.locked {
                s.grab = None;
            }
            if o.shift.abs() > 0.0 {
                if let Some(pos) = &mut s.pos {
                    pos.0 += o.shift;
                }
            }
            // Popped out, its own window moves and is held instead; one first drawn there opens
            // where it was left.
            if popped {
                if !fresh {
                    self.rynthai.popped_shift += o.shift;
                }
                self.rynthai.popped_hold = o.drag && !self.rynthai.state.prefs.locked;
            } else if o.drag && !FRAMED {
                // Bare, it is held by its header: the grab is where in it the pointer took hold.
                if let Some((x, y)) = s.pos {
                    s.grab = Some((ctx.input.mouse.0 - x, ctx.input.mouse.1 - y));
                }
            }
            if o.close {
                s.open = false;
            }
            // Where the dashboard itself was left, its drawers and the room made for them aside,
            // kept with its prefs once it is let go.
            let left = self.rynthai.state.dash_left - self.rynthai.state.aside();
            let down = self.rynthai.down;
            let at = s.pos.map(|(x, y)| {
                (
                    pyreal_primitives::num::to_i32((x + left).round()),
                    pyreal_primitives::num::to_i32(Down::of(down, y).round()),
                )
            });
            if s.grab.is_none() && at.is_some() && at != self.rynthai.state.prefs.at {
                self.rynthai.state.prefs.at = at;
                save = true;
            }
        }
        if self.tip.is_none() {
            self.tip = o.tip;
        }
        if save {
            self.rynthai.save();
        }
        for r in o.requests {
            self.rynthai_request(state, ctx.time, r, out);
        }
    }

    /// A range slider moved: shown at once, and asked of the client.
    pub(super) fn rynthai_reach(&mut self, s: Setting, v: f32) {
        let units = |v: f32| u32::try_from(pyreal_primitives::num::to_i32(v.round())).unwrap_or(0);
        let ask = match s {
            Setting::MonsterRange => ReachAsk::Monster(units(v)),
            Setting::NavReach => ReachAsk::Nav(units(v * 10.0)),
            Setting::RingRange => ReachAsk::Ring(units(v)),
            Setting::Blast => ReachAsk::Blast(units(v)),
            _ => return,
        };
        if let Some(r) = &mut self.automation.view.combat.reach {
            match ask {
                ReachAsk::Monster(m) => r.monster = m,
                ReachAsk::Nav(t) => r.nav_tenths = t,
                ReachAsk::Ring(m) => r.ring = m,
                ReachAsk::Blast(m) => r.blast = m,
            }
        }
        self.automation.combat_request(CombatRequest::Reach(ask));
    }

    /// Loot Mode's star: the looter's mode, shown at once and asked of the client.
    fn rynthai_loot_rares(&mut self, on: bool) {
        let value = if on { "rares" } else { "profile" };
        self.automation
            .view
            .knobs
            .insert(LOOT_MODE, value.to_owned());
        self.automation
            .request(AutomationRequest::Knob(LOOT_MODE, value.to_owned()));
    }

    /// The looter's corpse range in yards: shown at once and asked of the client.
    pub(super) fn rynthai_corpse_range(&mut self, yards: f32) {
        let yards = (yards.clamp(1.0, 60.0) * 10.0).round() / 10.0;
        self.automation
            .view
            .knobs
            .insert(CORPSE_RANGE, yards.to_string());
        self.automation
            .request(AutomationRequest::Knob(CORPSE_RANGE, yards.to_string()));
    }

    /// A change in the Outdoor Hunt window: shown at once, and asked of the client.
    pub(super) fn rynthai_hunt(&mut self, set: panel::HuntSet) {
        let metres = |v: f32| u32::try_from(pyreal_primitives::num::to_i32(v.round())).unwrap_or(0);
        let hunt = &mut self.automation.view.combat.hunt;
        let ask = match set {
            panel::HuntSet::Range(v) => {
                hunt.range = metres(v);
                HuntAsk::Range(hunt.range)
            }
            panel::HuntSet::Radius(v) => {
                hunt.radius = metres(v);
                HuntAsk::Radius(hunt.radius)
            }
            panel::HuntSet::Roam(on) => {
                hunt.roam = on;
                HuntAsk::Roam(on)
            }
            panel::HuntSet::Pick(i) => {
                hunt.pick = i;
                HuntAsk::Pick(i)
            }
            // Keep Hunting After Death is Keep Hunting While I Am Away's: after a death it
            // rebuffs, goes back and hunts on.
            panel::HuntSet::AfterDeath(on) => {
                let f = BotFeature::CombatUnattended;
                self.automation.view.features.entry(f).or_default().on = on;
                self.automation
                    .request(AutomationRequest::Switch { feature: f, on });
                return;
            }
            panel::HuntSet::OnLogin(on) => {
                hunt.on_login = on;
                hunt.patrol_on_login &= !on;
                HuntAsk::OnLogin(on)
            }
        };
        self.automation.combat_request(CombatRequest::Hunt(ask));
    }

    /// Turn `f` off if it is on.
    fn switch_off(&mut self, f: BotFeature) {
        if let Some(v) = self.automation.view.features.get_mut(&f).filter(|v| v.on) {
            v.on = false;
            self.automation.request(AutomationRequest::Switch {
                feature: f,
                on: false,
            });
        }
    }

    /// Whether the dungeon patrol runs: the Patrol key on, and Hunting a route walking it.
    fn patrolling(&self) -> bool {
        let a = &self.automation.view;
        a.combat.hunt.patrol
            && a.features
                .get(&BotFeature::CombatRoute)
                .is_some_and(|v| v.on)
    }

    /// Whether automation walks a route or a dungeon patrol now.
    #[must_use]
    pub fn navigating(&self) -> bool {
        let a = &self.automation.view;
        let on = |f: BotFeature| a.features.get(&f).is_some_and(|v| v.on);
        on(BotFeature::CombatRoute) || (a.combat.hunt.patrol && on(BotFeature::CombatRoam))
    }

    /// End Navigation on the Navigation card: a route or a dungeon patrol that automation walks
    /// stopped and Hunting a route turned off, as its switch turned off does; the waypoint is kept.
    pub(crate) fn end_navigation(&mut self) {
        let a = &mut self.automation.view;
        a.combat.hunt.patrol = false;
        a.combat.hunt.route = None;
        a.combat.hunt.has_route = false;
        a.combat.hunt.to_waypoint = false;
        if let Some(v) = a.features.get_mut(&BotFeature::CombatRoute) {
            v.on = false;
        }
        // A trip being planned again is not walked once planned.
        self.navigate.pending.take_if(|p| p.start);
        self.automation.request(AutomationRequest::EndNavigation);
    }

    /// Set the route list to none and stop the route being walked, shown at once and asked of
    /// the client.
    fn no_route(&mut self) {
        // A place past the list's end is no route, and drops To Waypoint too.
        let hunt = &mut self.automation.view.combat.hunt;
        if hunt.route.take().is_some() || std::mem::take(&mut hunt.has_route) {
            self.automation
                .combat_request(CombatRequest::Hunt(HuntAsk::Route(usize::MAX)));
        }
        self.switch_off(BotFeature::CombatRoute);
    }

    /// Line `i` of the route list was picked. A pick ends a patrol: a route takes its place,
    /// walked by Hunting a route as the patrol was, and no route stops the walking.
    fn rynthai_route(&mut self, i: usize) {
        let routes = self.automation.view.combat.hunt.routes.len();
        let patrolling = self.patrolling();
        // The patrol's own line.
        if i > routes {
            return;
        }
        if patrolling {
            self.patrol_chosen(false);
        }
        let Some(at) = i.checked_sub(1) else {
            self.no_route();
            return;
        };
        self.automation.view.combat.hunt.route = Some(at);
        self.automation
            .combat_request(CombatRequest::Hunt(HuntAsk::Route(at)));
    }

    /// Whether the Patrol key is on, shown at once and asked of the client.
    fn patrol_chosen(&mut self, on: bool) {
        self.automation.view.combat.hunt.patrol = on;
        self.automation
            .combat_request(CombatRequest::Hunt(HuntAsk::Patrol(on)));
    }

    /// The Patrol key (RynthAi's Dungeon Patrol). Starting asks the client to lay the patrol from
    /// where the character stands, which turns on Auto-Combat and Hunting a route to walk it.
    /// Stopping turns Hunting a route off, and the patrol waits to go on.
    fn rynthai_patrol(&mut self, on: bool) {
        self.patrol_key(on, HuntAsk::Patrol(on));
    }

    /// The Hunt key in a dungeon, where the Dungeon Patrol hunts as RynthAi's hunt says: the
    /// Patrol key's start, which the client says in the chat, and its stop.
    fn rynthai_hunt_patrol(&mut self, on: bool) {
        if on {
            self.patrol_key(true, HuntAsk::PatrolForHunt);
        } else {
            self.patrol_key(false, HuntAsk::Patrol(false));
            self.switch_off(BotFeature::CombatRoam);
        }
    }

    /// The Patrol key's start or stop, shown at once, with `ask` asked of the client for it.
    fn patrol_key(&mut self, on: bool, ask: HuntAsk) {
        self.automation.view.combat.hunt.patrol = on;
        self.automation.combat_request(CombatRequest::Hunt(ask));
        if on {
            // The patrol takes the route's place, and an area isn't hunted with a route.
            if self.automation.view.combat.hunt.route.take().is_some() {
                self.automation
                    .combat_request(CombatRequest::Hunt(HuntAsk::Route(usize::MAX)));
            }
            self.switch_off(BotFeature::CombatRoam);
        } else {
            self.switch_off(BotFeature::CombatRoute);
        }
    }

    /// A setting of [`KNOB_SETTINGS`] changed: shown at once, and asked of the client.
    fn rynthai_knob(&mut self, s: Setting, v: f32) {
        let Some((_, key, code)) = KNOB_SETTINGS.into_iter().find(|(k, _, _)| *k == s) else {
            return;
        };
        let Some(word) = code.write(&Val::Num(f64::from(v))) else {
            return;
        };
        self.automation.view.knobs.insert(key, word.clone());
        self.automation.request(AutomationRequest::Knob(key, word));
    }

    /// A Recharge drawer setting changed: shown at once, and asked of the client.
    pub(super) fn rynthai_recharge(&mut self, s: Setting, v: f32) {
        let on = v > 0.5;
        let line = RECHARGE_LINES.into_iter().find(|(k, _)| *k == s);
        let hold = RECHARGE_HOLDS.iter().position(|(k, _)| *k == s);
        let ask = if let Some((_, key)) = line {
            let n = u32::try_from(pyreal_primitives::num::to_i32(v.round())).unwrap_or(0);
            RechargeAsk::Line(
                key,
                if key == RECOVERY_RETRY {
                    n.clamp(1000, 5000)
                } else {
                    n.min(100)
                },
            )
        } else if let Some(i) = hold {
            RechargeAsk::Hold(RECHARGE_HOLDS[i].1, !on)
        } else if s == Setting::FailsafeRecall {
            RechargeAsk::FailsafeRecall(on)
        } else {
            // A drawer setting kept as a client setting (Approach range from the Settings window).
            self.rynthai_knob(s, v);
            return;
        };
        if let Some(r) = &mut self.automation.view.recharge {
            match &ask {
                RechargeAsk::Line(key, percent) => {
                    for (k, v) in &mut r.lines {
                        if k == key {
                            *v = *percent;
                        }
                    }
                }
                RechargeAsk::FailsafeRecall(on) => r.failsafe_recall = *on,
                RechargeAsk::Hold(_, on) => {
                    if let Some(i) = hold {
                        r.held[i] = *on;
                    }
                }
            }
        }
        self.automation.request(AutomationRequest::Recharge(ask));
    }

    /// Report a Bug opened from here starts with the automation logs ticked.
    /// What the automation does now, as a chat line (Why Is It Doing That? and `/ra why`).
    pub(crate) fn automation_why(&self) -> pyreal_client_contract::UiRequest {
        let line = self.automation.view.run_line.trim();
        let line = if line.is_empty() {
            "nothing is running."
        } else {
            line
        };
        pyreal_client_contract::UiRequest::DisplayChatText {
            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
            channel: pyreal_client_model::chat::text_type::DEFAULT,
            text: format!("RynthAi: {line}"),
        }
    }

    fn note_from_automation(&mut self, w: Window) {
        if w == Window::ReportProblem && !self.is_open(WindowId::BugReport) {
            self.bug_report.from_automation = true;
        }
    }

    pub(crate) fn rynthai_request(
        &mut self,
        state: &GameState,
        now: f64,
        r: Request,
        out: &mut Outcome,
    ) {
        match r {
            Request::Run(true) => {
                // After automation stopped itself Start goes on with what it turned off.
                if matches!(self.automation.view.run, RunState::Off | RunState::Stopped)
                    && !waits(&self.automation.view)
                {
                    let f = BotFeature::Vitals;
                    self.automation.view.features.entry(f).or_default().on = true;
                    self.automation.request(AutomationRequest::Switch {
                        feature: f,
                        on: true,
                    });
                }
                self.automation.request(AutomationRequest::Resume);
            }
            Request::Run(false) => self.automation.request(AutomationRequest::Pause),
            Request::Switch(Key::Meta, on) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::Switch(on)));
            }
            Request::Switch(Key::Sort, on) => {
                self.automation
                    .request(AutomationRequest::Sort(ScreenAsk::Auto(on)));
            }
            Request::Switch(Key::Patrol, on) => self.rynthai_patrol(on),
            Request::Switch(Key::Camp, on) => self.camp_switch(on),
            // In a dungeon the Hunt key starts the Dungeon Patrol, and stops the one running.
            Request::Switch(Key::Hunt, on) if state.in_dungeon && (on || self.patrolling()) => {
                self.rynthai_hunt_patrol(on);
            }
            Request::Switch(key, on) => {
                // The Hunt key hunts an area as Where to Hunt says, a patrol no longer.
                if key == Key::Hunt && on {
                    self.patrol_chosen(false);
                    self.no_route();
                }
                // A route and an area aren't hunted at once, so the key pressed takes over.
                if key == Key::Navigation && on {
                    self.switch_off(BotFeature::CombatRoam);
                }
                if let Some(f) = feature(key) {
                    self.automation.view.features.entry(f).or_default().on = on;
                    self.automation.view.waiting.remove(&f);
                    self.automation
                        .request(AutomationRequest::Switch { feature: f, on });
                }
            }
            Request::Toggle(Window::ExperienceTracker) => {
                let on = !self.xp_tracker.on;
                self.xp_tracker.on = on;
                out.settings
                    .push((super::xp_tracker::ON_KEY.into(), on.to_string()));
            }
            Request::Toggle(Window::DayNight) => {
                let on = !self.day_night_shown();
                self.show_day_night(on);
            }
            Request::Toggle(Window::Bar) => {
                let on = !self.rynth_bar_shown();
                self.show_rynth_bar(on);
            }
            // The Buffing key's right-click: the Settings window on its Buffing tab, closed again
            // from there.
            Request::Toggle(Window::Buffing) => {
                self.note_from_automation(Window::Buffing);
                let tabs = super::rynth_settings::tabs();
                let on_tab = tabs
                    .get(self.rynth_settings.tab)
                    .is_some_and(|t| t.name == "Buffing");
                if self.is_open(WindowId::RynthSettings) && on_tab {
                    self.toggle(WindowId::RynthSettings, now);
                } else {
                    self.rynth_settings.show_tab("Buffing");
                    self.open(WindowId::RynthSettings, now);
                }
            }
            Request::Toggle(Window::Character) => {
                self.show_oracle(Tab::Character, now);
            }
            Request::Toggle(Window::Fellowship) => {
                self.show_oracle(Tab::Fellowship, now);
            }
            Request::Toggle(w) => {
                self.note_from_automation(w);
                if let Some(id) = place(w) {
                    self.toggle(id, now);
                }
            }
            // As the Settings window's Item Counts button does.
            Request::Open(Window::ItemCounts) => {
                if !self.show_item_counts {
                    out.settings.push(("item-counts".into(), "true".into()));
                }
                self.open(WindowId::Inventory, now);
            }
            Request::Open(w) => {
                if w == Window::Pets {
                    self.item_rules.show_pets();
                }
                self.note_from_automation(w);
                if let Some(id) = place(w) {
                    self.open(id, now);
                }
            }
            Request::ClearBusy => out
                .requests
                .push(pyreal_client_contract::UiRequest::ClearBusy),
            Request::Why => out.requests.push(self.automation_why()),
            Request::Choose(FileKind::Loot, i) => {
                let name = self
                    .rynthai
                    .view
                    .file(FileKind::Loot)
                    .and_then(|f| f.items.get(i).cloned());
                if let Some(n) = name {
                    self.automation
                        .request(AutomationRequest::Loot(LootAsk::Profile(Some(n))));
                }
            }
            Request::Choose(FileKind::Meta, i) => {
                let name = self
                    .rynthai
                    .view
                    .file(FileKind::Meta)
                    .and_then(|f| f.items.get(i).cloned());
                if let Some(n) = name {
                    self.automation
                        .request(AutomationRequest::Meta(MetaRequest::Choose(n)));
                }
            }
            Request::Choose(FileKind::Nav, i) => self.rynthai_route(i),
            Request::OpenFolder(FileKind::Meta) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::OpenFolder));
            }
            Request::Reload(FileKind::Meta) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::Reload));
            }
            Request::Set(Setting::LowPowerBackground, v) => {
                self.automation.set_low_power_switch(v > 0.5);
            }
            Request::Set(Setting::CorpseRange, yards) => self.rynthai_corpse_range(yards),
            Request::Set(
                s @ (Setting::MonsterRange
                | Setting::NavReach
                | Setting::RingRange
                | Setting::Blast),
                v,
            ) => self.rynthai_reach(s, v),
            Request::Set(s, v) if KNOB_SETTINGS.iter().any(|(k, _, _)| *k == s) => {
                self.rynthai_knob(s, v);
            }
            Request::Set(s, v) => match PATROL_TUNES.into_iter().find(|(k, _)| *k == s) {
                Some((_, tune)) => {
                    let n = pyreal_primitives::num::to_i32((v * 100.0).round());
                    let n = u32::try_from(n.max(0)).unwrap_or(0);
                    if let Some(i) = Tune::ALL.iter().position(|t| *t == tune) {
                        self.automation.view.combat.hunt.walking[i] = n;
                    }
                    self.automation
                        .combat_request(CombatRequest::Hunt(HuntAsk::Walking(tune, n)));
                }
                None => self.rynthai_recharge(s, v),
            },
            Request::Replenish(on) => {
                if let Some(r) = &mut self.automation.view.recharge {
                    r.held = [!on; 3];
                }
                self.automation
                    .request(AutomationRequest::Recharge(RechargeAsk::Hold("all", !on)));
            }
            Request::ForceRebuff(on) => {
                self.automation.request(AutomationRequest::Rebuff(on));
            }
            Request::Choose(FileKind::Buffs, i) => {
                if let Some(b) = &mut self.automation.view.buffs {
                    if let Some(n) = b.profiles.get(i).cloned() {
                        b.chosen.clone_from(&n);
                        self.automation.request(AutomationRequest::BuffProfile(n));
                    }
                }
            }
            Request::ResetRates => self.xp_tracker.rates.reset(now),
            Request::Hunt(set) => self.rynthai_hunt(set),
            Request::LootRares(on) => self.rynthai_loot_rares(on),
            Request::ScriptWindow(script, id, on) => self.lua.show_window(&script, id, on),
            Request::PopOut(true) => self.pop_out(WindowId::RynthAi),
            Request::PopOut(false) => self.dock(WindowId::RynthAi),
            Request::SummonPets(on) => {
                let a = super::automation::PetsAsk::Summon(on);
                if let Some(p) = &mut self.automation.view.pet {
                    p.summon = on;
                }
                if let Some(p) = &mut self.item_rules.view.pets {
                    p.summon = on;
                }
                self.monster_rules.note_pets(&a);
                self.automation
                    .combat_request(super::automation::CombatRequest::Pets(a));
            }
            // The cell is read from the next frame's game, as a typed command reads it.
            Request::Hazard(mark) => {
                self.automation_word(&["hazard", if mark { "add" } else { "del" }]);
            }
            Request::Choose(k @ (FileKind::Profile | FileKind::Layout), i) => {
                let name = self
                    .rynthai
                    .view
                    .file(k)
                    .and_then(|f| f.items.get(i).cloned());
                if let Some(n) = name {
                    self.automation
                        .request(AutomationRequest::Named(named_kind(k), NamedAct::Choose(n)));
                }
            }
            Request::OpenFolder(k) => {
                self.automation.request(AutomationRequest::Named(
                    named_kind(k),
                    NamedAct::OpenFolder,
                ));
            }
            Request::Reload(k) => {
                self.automation
                    .request(AutomationRequest::Named(named_kind(k), NamedAct::Reload));
            }
            Request::File(k, act) => {
                let act = match act {
                    FileAct::Save => NamedAct::Save,
                    FileAct::SaveAs { name, replace } => NamedAct::SaveAs { name, replace },
                    FileAct::New(n) => NamedAct::New(n),
                    FileAct::Rename(n) => NamedAct::Rename(n),
                    FileAct::Delete => NamedAct::Delete,
                    FileAct::Import => {
                        self.exchange
                            .requests
                            .push(FileRequest::Import(Subject::Profile, &["json", "usd"]));
                        return;
                    }
                };
                self.automation
                    .request(AutomationRequest::Named(named_kind(k), act));
                let _ = state;
            }
        }
    }
}

/// The settings row each of RynthAi's marks an import may set is kept in.
const IMPORTED_MARKS: [(&str, &str); 5] = [
    (
        "NavRingThickness",
        "navigation/nav-marker-display/ring-thickness",
    ),
    (
        "NavLineThickness",
        "navigation/nav-marker-display/line-thickness",
    ),
    (
        "NavLabelMode",
        "navigation/nav-marker-display/waypoint-labels",
    ),
    ("NavGuideLine", "navigation/nav-marker-display/guide-line"),
    ("ShowLosLine", "combat/line-of-sight/show-line-of-sight"),
];

impl Windows {
    /// A profile the host read for the Profile file menu goes to the engine, and the marks an
    /// import set are kept as this computer's settings.
    pub fn follow_profile_import(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if let Some(text) = self.exchange.take_reply(Subject::Profile) {
            let file = std::mem::take(&mut self.exchange.file);
            self.automation.request(AutomationRequest::Named(
                NamedKind::Profile,
                NamedAct::Import { file, text },
            ));
        }
        for (name, n) in std::mem::take(&mut self.rynthai.imported_marks) {
            if let Some((_, id)) = IMPORTED_MARKS.iter().find(|(m, _)| *m == name) {
                self.rynth_write(state, id, &Val::Num(n), now, out);
            }
        }
    }
}

/// The Mini Remote's pet: the one out, else the next combat essence.
fn pet_name(p: Option<&super::automation::PetRemoteView>) -> Option<String> {
    let p = p?;
    p.out
        .as_ref()
        .map(|o| o.name.clone())
        .or_else(|| p.line.as_ref().map(|(n, _)| n.clone()))
}

/// A time as RynthAi's Mini Remote shows it: `1:05`, or `1:02:05` past an hour.
fn pet_clock(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Beside the pet's name: the time it has left, or how long it has been out while the server has
/// not said; how the next essence stands with none out.
fn pet_note(p: Option<&super::automation::PetRemoteView>) -> Option<(String, panel::PetTone)> {
    use panel::PetTone;
    let p = p?;
    let healing = p.line.as_ref().is_some_and(|(_, s)| s == "Healing");
    if let Some(o) = &p.out {
        if healing {
            return Some(("Healing".to_owned(), PetTone::Busy));
        }
        return Some(match o.left {
            Some(left) => {
                let tone = if left <= 30 {
                    PetTone::Low
                } else if left <= 90 {
                    PetTone::Busy
                } else {
                    PetTone::Good
                };
                (format!("{} left", pet_clock(left)), tone)
            }
            None => (format!("Out {}", pet_clock(o.out_for)), PetTone::Quiet),
        });
    }
    let (_, state) = p.line.as_ref()?;
    let tone = match state.as_str() {
        "Ready" | "Out" => PetTone::Good,
        "Healing" => PetTone::Busy,
        _ => PetTone::Low,
    };
    Some((state.clone(), tone))
}
