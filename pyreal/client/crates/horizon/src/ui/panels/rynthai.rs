//! The RynthAi window: RynthAi's dashboard ([`pyreal_rynthai_panel`]) as one of the interface's
//! windows, over the run controller.
//!
//! The panel draws and says what the player pressed; this file is its host. It fills the panel's
//! [`View`] from the run controller's view and the game, and turns its [`Request`]s into
//! automation requests, the windows it opens and the settings it changes. What the
//! panel has a control for and Pyreal has nothing behind is left out of the view, so the panel
//! greys it and says so.

use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel as panel;

use panel::{
    FileAct, FileKind, FileRow, FileVerb, Key, NavKind, Request, Run, Setting, Stance, Switch,
    View, Window,
};

use super::automation::{
    AutomationRequest, CombatRequest, HuntAsk, LootAsk, MetaRequest, NamedAct, NamedKind, ReachAsk,
    RechargeAsk, RunState, RECHARGE_VITALS,
};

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
                    "Pyreal has no loot editor yet: a loot profile is saved by the tool that made it.",
                    "Pyreal has no loot editor yet: make a loot profile in VTClassic or RynthAi and put it in the Loot folder.",
                ),
                _ => (
                    "Pyreal doesn't edit metas: a meta is saved by the tool that made it.",
                    "Pyreal doesn't edit metas: make one in RynthScript or VTank and put it in the Meta folder.",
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
            let entries = "Buff profiles are entries in one list in the character's settings, so they have no file of their own. Pyreal has no buff profile editor yet.";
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
    /// The window's size in layout units, as its panel and drawers want it: [`Windows::geometry_of`].
    pub size: Option<(f32, f32)>,
    /// When the client and the run came up, on the interface's clock.
    started: Option<f64>,
    run_since: Option<f64>,
    /// The view last shown, for tests.
    pub view: View,
    /// The panel's file, once read: [`RynthAiWindow::load_from`].
    path: Option<std::path::PathBuf>,
}

/// Whether the dashboard stands in the interface's own window frame, with its title bar. It
/// doesn't: it is RynthAi's compact panel on its own ground, moved by its header, closed by its
/// X, as RynthAi draws it. Set this to `true` for the standard frame round it; nothing else needs
/// to change.
pub const FRAMED: bool = false;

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

/// Where a panel window opens in the interface: the window, and the Settings tab it shows.
const fn place(w: Window) -> Option<(WindowId, Option<usize>)> {
    Some(match w {
        Window::Monsters => (WindowId::Monsters, None),
        Window::Routes => (WindowId::Navigation, None),
        Window::LootRules => (WindowId::LootEditor, None),
        Window::CommandButtons => (
            WindowId::Options,
            Some(super::options::tab::COMMAND_BUTTONS),
        ),
        Window::Sorting => (WindowId::LootSorting, None),
        Window::Settings => (WindowId::RynthSettings, None),
        Window::DungeonMap | Window::WorldMap => (WindowId::Map, None),
        Window::Inventory => (WindowId::Inventory, None),
        Window::Items => (WindowId::Items, None),
        Window::Character | Window::Skills => (WindowId::Character, None),
        Window::Spells => (WindowId::Actions, None),
        Window::Quests => (WindowId::Journal, None),
        Window::Fellowship => (WindowId::Social, None),
        Window::ReportProblem => (WindowId::BugReport, None),
        // Buffing, Meta, Trade shop and Rates opened the Automation window, which is gone.
        Window::Buffing
        | Window::Meta
        | Window::TradeShop
        | Window::Automation
        | Window::Plugins
        | Window::ItemCounts
        | Window::Characters => return None,
    })
}

const ALL_WINDOWS: [Window; 23] = [
    Window::Monsters,
    Window::Buffing,
    Window::Routes,
    Window::LootRules,
    Window::Meta,
    Window::Sorting,
    Window::Settings,
    Window::DungeonMap,
    Window::WorldMap,
    Window::Inventory,
    Window::Items,
    Window::Character,
    Window::Plugins,
    Window::Spells,
    Window::Quests,
    Window::Fellowship,
    Window::Skills,
    Window::ItemCounts,
    Window::Characters,
    Window::ReportProblem,
    Window::CommandButtons,
    Window::TradeShop,
    Window::Automation,
];

/// The feature behind each of the panel's keys that has one.
const fn feature(key: Key) -> Option<BotFeature> {
    Some(match key {
        Key::Combat => BotFeature::Combat,
        Key::Buffing => BotFeature::SelfBuff,
        Key::Navigation => BotFeature::CombatRoute,
        Key::Looting => BotFeature::Loot,
        Key::Hunt => BotFeature::CombatRoam,
        Key::Meta | Key::Sort | Key::Patrol => return None,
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

/// The Recharge drawer's No recharge for now boxes, in [`RECHARGE_VITALS`]' order.
const RECHARGE_HOLDS: [(Setting, &str); 3] = [
    (Setting::NoHealthRecharge, RECHARGE_VITALS[0]),
    (Setting::NoStaminaRecharge, RECHARGE_VITALS[1]),
    (Setting::NoManaRecharge, RECHARGE_VITALS[2]),
];

/// The activities, by the activity ids RynthAi's line knows, in the order the turn goes to them.
const ACTIVITIES: [(BotFeature, &str); 8] = [
    (BotFeature::Vitals, "auto-heal"),
    (BotFeature::Combat, "auto-combat"),
    (BotFeature::Loot, "auto-loot"),
    (BotFeature::SelfBuff, "auto-buff"),
    (BotFeature::CombatRoute, "hunt-route"),
    (BotFeature::CombatRoam, "hunt-area"),
    (BotFeature::Follow, "follow"),
    (BotFeature::VendorTrip, "auto-sell"),
];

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
/// The dashboard itself (`keep`, [`keep`]) stays on the screen; a drawer may reach past its edge,
/// so opening one never moves the dashboard. `saved` is where the dashboard was left.
pub(super) fn bare_window(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    s: &mut pyreal_ui_kit::widgets::WindowState,
    size: (f32, f32),
    default_pos: (f32, f32),
    saved: Option<(i32, i32)>,
    keep: Option<(f32, f32, f32, f32)>,
) -> pyreal_ui_kit::widgets::WindowOut {
    p.surface();
    let k = p.scale;
    let (w, h) = (size.0 * k, size.1 * k);
    let (kx, ky, kw, kh) = keep.unwrap_or((0.0, 0.0, w, h));
    #[allow(clippy::cast_precision_loss)]
    // LINT-OK: a place on the screen.
    let saved = saved.map(|(x, y)| (x as f32 - kx, y as f32 - ky));
    let (mut x, mut y) = s.pos.or(saved).unwrap_or(default_pos);
    if let Some((gx, gy)) = s.grab {
        if ctx.input.down[0] {
            x = ctx.input.mouse.0 - gx;
            y = ctx.input.mouse.1 - gy;
            ctx.input.captured = true;
        } else {
            s.grab = None;
        }
    }
    // Whatever the scale, the dashboard stays on the screen.
    x = if kw < p.screen.0 {
        x.clamp(-kx, p.screen.0 - kw - kx)
    } else {
        -kx
    };
    y = if kh < p.screen.1 {
        y.clamp(-ky, p.screen.1 - kh - ky)
    } else {
        -ky
    };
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
    }
}

impl Windows {
    /// What the panel is shown this frame.
    fn rynthai_view(&mut self, state: &GameState, now: f64) -> View {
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
                on: on(f),
                not: if g.is_refused() {
                    g.sentence()
                        .or_else(|| Some("This world doesn't allow it.".to_owned()))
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
        let acting = ACTIVITIES.iter().find_map(|(f, id)| {
            let v = a.features.get(f)?;
            let doing = v.doing.clone().filter(|d| v.on && !d.trim().is_empty())?;
            Some(((*id).to_owned(), Some(doing)))
        });
        let metas = a.metas.as_ref();
        let meta_state = metas
            .and_then(|m| m.states.iter().find(|s| s.now).map(|s| s.name.clone()))
            .unwrap_or_else(|| "Default".to_owned());
        let meta = metas.map_or_else(
            || Switch::not("No character in the world."),
            |m| Switch {
                on: m.on,
                not: m
                    .chosen
                    .is_none()
                    .then(|| "No meta is chosen: pick one in Loaded files.".to_owned()),
            },
        );
        let hunt = &a.combat.hunt;
        let route_line = hunt.route_line.to_lowercase();
        let nav_kind = if on(BotFeature::CombatRoute) {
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
            .filter(|w| place(*w).is_some_and(|(id, _)| self.offers(id)))
            .collect();
        let open: Vec<Window> = ALL_WINDOWS
            .into_iter()
            .filter(|w| {
                place(*w).is_some_and(|(id, tab)| {
                    self.is_open(id) && tab.is_none_or(|t| self.options_page.tab == t)
                })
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
                files.push((
                    kind,
                    FileRow {
                        items: r.items.clone(),
                        chosen,
                        not: None,
                        verbs: file_verbs(kind, chosen.is_some()),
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
            files.push((
                FileKind::Nav,
                FileRow {
                    items: hunt.routes.clone(),
                    chosen: hunt.route,
                    not: hunt.meta_says.clone(),
                    verbs: file_verbs(FileKind::Nav, hunt.route.is_some()),
                },
            ));
        }
        let settings = self.rynthai_settings();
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
            pet: None,
        };
        let sort_refused = super::sort::refusal(state);
        View {
            colours: self.options_page.rynth_colours.custom().copied(),
            in_world: state.in_world,
            run,
            run_not: match a.run {
                RunState::Off => Some("Nothing is on: turn a feature on with its key.".to_owned()),
                _ => None,
            },
            run_line: a.run_line.clone(),
            acting,
            combat: switch(BotFeature::Combat),
            buffing: switch(BotFeature::SelfBuff),
            navigation: switch(BotFeature::CombatRoute),
            looting: switch(BotFeature::Loot),
            meta,
            sort: Some(Switch {
                on: self.sort_loot,
                not: sort_refused,
            }),
            sorting: self.sorting_loot(state) && state.item_run.is_some(),
            hunt: switch(BotFeature::CombatRoam),
            patrol_start: Switch::not(
                "RynthAi's dungeon patrol isn't in Pyreal yet. The Hunt key's Roam an Area visits a dungeon's rooms.",
            ),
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
            settings,
            remote,
            patrol: panel::Patrol {
                dungeon: None,
                routes: hunt.routes.clone(),
            },
            selected: state.target.as_ref().map(|t| t.name.clone()),
            hunt_window: self.hunt_window(state),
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
        if let Some(l) = &a.loot {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: a range in metres, well under f32's whole numbers.
            let metres = l.range as f32;
            settings.push((Setting::CorpseRange, metres / METRES_PER_YARD));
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
                settings.push((s.0, if held { 1.0 } else { 0.0 }));
            }
            settings.push((
                Setting::FailsafeRecall,
                if r.failsafe_recall { 1.0 } else { 0.0 },
            ));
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
        // RynthAi's four lines, from what the hunt says it does.
        let status = if lower.starts_with("walking to") {
            "Walking to a monster."
        } else if lower.contains("roaming") || lower.contains("patrolling") {
            "Roaming the area for monsters."
        } else if lower.contains("out of") {
            "Walking back out of a building."
        } else {
            "Waiting for a monster in range."
        };
        let note = row.and_then(|r| r.problem.clone().or_else(|| r.notes.last().cloned()));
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
                        .or_else(|| Some("This world doesn't allow it.".to_owned()))
                } else {
                    None
                },
            },
        }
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
        let o = panel::frame(p, ctx, body, &view, &mut self.rynthai.state);
        self.rynthai.view = view;
        if let Some((w, h)) = self.rynthai.state.body {
            self.rynthai.size = Some(if FRAMED {
                pyreal_ui_kit::widgets::window_size_for(p, (w, h))
            } else {
                (w, h)
            });
        }
        let mut save = o.prefs_changed;
        if let Some(s) = self.states.get_mut(&WindowId::RynthAi) {
            // Locked, nothing moves it; a drawer opening on the left moves it left, so the
            // dashboard itself stays where it was.
            if self.rynthai.state.prefs.locked {
                s.grab = None;
            }
            if o.shift.abs() > 0.0 {
                if let Some(pos) = &mut s.pos {
                    pos.0 += o.shift;
                }
            }
            // Bare, it is held by its header: the grab is where in it the pointer took hold.
            if o.drag && !FRAMED {
                if let Some((x, y)) = s.pos {
                    s.grab = Some((ctx.input.mouse.0 - x, ctx.input.mouse.1 - y));
                }
            }
            if o.close {
                s.open = false;
            }
            // Where the dashboard itself was left, its drawers aside, kept with its prefs once
            // it is let go.
            let left = self.rynthai.state.dash_left;
            let at = s.pos.map(|(x, y)| {
                (
                    pyreal_primitives::num::to_i32((x + left).round()),
                    pyreal_primitives::num::to_i32(y.round()),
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
                HuntAsk::OnLogin(on)
            }
        };
        self.automation.combat_request(CombatRequest::Hunt(ask));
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
            RechargeAsk::Hold(RECHARGE_HOLDS[i].1, on)
        } else if s == Setting::FailsafeRecall {
            RechargeAsk::FailsafeRecall(on)
        } else {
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

    fn rynthai_request(&mut self, state: &GameState, now: f64, r: Request, out: &mut Outcome) {
        match r {
            Request::Run(true) => self.automation.request(AutomationRequest::Resume),
            Request::Run(false) => self.automation.request(AutomationRequest::Pause),
            Request::Switch(Key::Meta, on) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::Switch(on)));
            }
            Request::Switch(Key::Sort, on) => {
                out.settings
                    .push(("sort-loot".into(), if on { "true" } else { "false" }.into()));
            }
            Request::Switch(key, on) => {
                if let Some(f) = feature(key) {
                    self.automation.view.features.entry(f).or_default().on = on;
                    self.automation
                        .request(AutomationRequest::Switch { feature: f, on });
                }
            }
            Request::Toggle(w) => {
                if let Some((id, tab)) = place(w) {
                    match tab {
                        // Shown on the tab asked for; closed only when it is already on it.
                        Some(t) if self.is_open(id) && self.options_page.tab != t => {
                            self.options_page.tab = t;
                        }
                        Some(t) => {
                            self.options_page.tab = t;
                            self.toggle(id, now);
                        }
                        None => self.toggle(id, now),
                    }
                }
            }
            Request::Why => {
                let line = if self.automation.view.run_line.trim().is_empty() {
                    "RynthAi: nothing is running.".to_owned()
                } else {
                    format!("RynthAi: {}", self.automation.view.run_line)
                };
                out.requests
                    .push(pyreal_client_contract::UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_client_model::chat::text_type::DEFAULT,
                        text: line,
                    });
            }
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
            Request::Choose(FileKind::Nav, i) => {
                self.automation
                    .combat_request(CombatRequest::Hunt(HuntAsk::Route(i)));
            }
            Request::OpenFolder(FileKind::Meta) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::OpenFolder));
            }
            Request::Reload(FileKind::Meta) => {
                self.automation
                    .request(AutomationRequest::Meta(MetaRequest::Reload));
            }
            Request::Set(Setting::CorpseRange, yards) => {
                let metres = pyreal_primitives::num::to_i32((yards * METRES_PER_YARD).round());
                let metres = u32::try_from(metres.max(1)).unwrap_or(1);
                self.automation
                    .request(AutomationRequest::Loot(LootAsk::Range(metres)));
            }
            Request::Set(
                s @ (Setting::MonsterRange
                | Setting::NavReach
                | Setting::RingRange
                | Setting::Blast),
                v,
            ) => self.rynthai_reach(s, v),
            Request::Set(s, v) => self.rynthai_recharge(s, v),
            Request::NoRecharge(on) => {
                if let Some(r) = &mut self.automation.view.recharge {
                    r.held = [on; 3];
                }
                self.automation
                    .request(AutomationRequest::Recharge(RechargeAsk::Hold("all", on)));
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
                };
                self.automation
                    .request(AutomationRequest::Named(named_kind(k), act));
                let _ = state;
            }
        }
    }
}
