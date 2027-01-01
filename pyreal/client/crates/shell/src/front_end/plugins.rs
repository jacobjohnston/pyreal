//! The plugins in the interface. Their windows, HUDs, bar, hotkeys, the marks they draw in the
//! world and on the radar and the map, the host's questions to the player and its own windows:
//! the interface seats the plugin windows among its own, with their HUDs, bar and marks, and asks
//! the host's questions in its own top tier ([`ClientShell::seat_plugins_in_horizon`]). The marks
//! are worked out here ([`plugin_marks`]).

use pyreal_client_runtime::app::PlaceMark;
use pyreal_plugin_host::{PluginHook, PluginHost};
use pyreal_primitives::ObjectId;

use super::{ClientShell, Cx};
use crate::platform::host::Host;

/// How far over its place a plugin's marker in the world stands, metres.
const MARKER_RISE: f32 = 2.0;

/// What the shell keeps for the plugins from one frame to the next.
#[derive(Debug, Default)]
pub(crate) struct PluginSurface {
    /// Which of Ctrl, Shift and Alt are held, for the plugins' hotkeys.
    pub(super) modifiers: (bool, bool, bool),
    /// The plugin host's windows as the interface keeps them.
    views: ViewCache,
    /// Which of the plugins' world labels the world hides, from the depth at their anchors.
    pub(crate) occlusion: pyreal_plugin_ui::LabelOcclusion,
    /// The plugins' windows of their own drawing, over Horizon's own windows.
    pub(crate) immediate: super::plugin_immediate::ImmediateHost,
    /// Where the pointer is, in the window's pixels.
    pub(super) pointer: (f32, f32),
    /// The player's keys as the plugins reach them.
    pub(crate) keys: super::plugin_bindings::PluginKeys,
    /// What the player carries on the pointer, between Horizon and the plugins' windows.
    pub(crate) drag: super::plugin_drag::Drags,
    /// Whether the pictures the plugins' paths and a journey's trail are drawn with are uploaded.
    trail_uploaded: bool,
    /// The plugins' own pictures uploaded for their paths, by hash: each picture's width over its
    /// height, or `None` for one that would not decode.
    path_pictures: std::collections::BTreeMap<u64, Option<f32>>,
}

/// What the player did on a plugin surface or on the game's map, handed to the plugin host: it
/// reaches the plugins at the host's next step.
pub(super) fn deliver(host: &mut PluginHost, input: pyreal_plugin_ui::Input) {
    use pyreal_plugin_host::UiInput;
    use pyreal_plugin_ui::Input;
    let (plugin, window, input) = match input {
        Input::Map(click) => {
            host.map_click(&click);
            return;
        }
        Input::Bar { plugin } => {
            if let Err(e) = host.toggle_window(&plugin) {
                tracing::debug!("a plugin bar click went nowhere: {e}");
            }
            return;
        }
        Input::Command { plugin, verb } => {
            if let Err(e) = host.run_command(&plugin, &verb) {
                tracing::debug!("a plugin command from a slot went nowhere: {e}");
            }
            return;
        }
        Input::Resize {
            plugin,
            window,
            width,
            height,
        } => (plugin, window, UiInput::Resize { width, height }),
        Input::Click {
            plugin,
            window,
            node,
        } => (plugin, window, UiInput::Click { node }),
        Input::Toggle {
            plugin,
            window,
            node,
            value,
        } => (
            plugin,
            window,
            UiInput::Change {
                node,
                value: pyreal_plugin_api::Value::Bool(value),
            },
        ),
        Input::Select {
            plugin,
            window,
            node,
            row,
            column,
        } => (
            plugin,
            window,
            UiInput::Select {
                node,
                rows: vec![row],
                column,
            },
        ),
        Input::Close { plugin, window } => (plugin, window, UiInput::Close),
        Input::Canvas {
            plugin,
            window,
            node,
            x,
            y,
            wheel,
            dx,
            dy,
        } => (
            plugin,
            window,
            UiInput::Canvas {
                node,
                x,
                y,
                wheel,
                dx,
                dy,
            },
        ),
        Input::Minimize {
            plugin,
            window,
            minimized,
        } => (
            plugin,
            window,
            if minimized {
                UiInput::Minimize
            } else {
                UiInput::Restore
            },
        ),
        Input::Set {
            plugin,
            window,
            node,
            value,
        } => (plugin, window, UiInput::Change { node, value }),
    };
    if let Err(e) = host.ui_input(&plugin, &window, input) {
        tracing::debug!("a plugin window input went nowhere: {e}");
    }
}

/// The plugin bar's buttons: the plugins active here that have a window.
pub(super) fn bar_items(host: &PluginHost) -> Vec<pyreal_plugin_ui::BarItem> {
    host.bar()
        .into_iter()
        .filter(|e| e.window.is_some())
        .map(|e| pyreal_plugin_ui::BarItem {
            plugin: e.id,
            name: e.name,
            state: e.state,
            open: e.open,
        })
        .collect()
}

/// Where the plugin bar opens and how wide, as remembered for the character: the top left of
/// the game area at first, as wide as its buttons.
pub(super) fn bar_at(host: &PluginHost) -> pyreal_plugin_ui::BarPlace {
    let v = host.layout("bar");
    #[allow(clippy::cast_precision_loss)]
    let at = v
        .and_then(|v| Some((v.get("x").as_i64()?, v.get("y").as_i64()?)))
        .map_or((8.0, 8.0), |(x, y)| (x as f32, y as f32));
    #[allow(clippy::cast_precision_loss)]
    let width = v
        .and_then(|v| v.get("w").as_i64())
        .map(|w| w.clamp(1, 100_000) as f32);
    pyreal_plugin_ui::BarPlace { at, width }
}

/// Where plugin window `(plugin, window)` was left, and the size the player gave it, as
/// remembered for the character.
#[allow(clippy::type_complexity)] // a place and a size, read in two places
fn kept(host: &PluginHost, plugin: &str, window: &str) -> Option<((f32, f32), Option<(f32, f32)>)> {
    let v = host.layout(&format!("at/{plugin}/{window}"))?;
    #[allow(clippy::cast_precision_loss)]
    let at = (v.get("x").as_i64()? as f32, v.get("y").as_i64()? as f32);
    #[allow(clippy::cast_precision_loss)]
    let size = v
        .get("w")
        .as_i64()
        .zip(v.get("h").as_i64())
        .map(|(w, h)| (w.clamp(1, 100_000) as f32, h.clamp(1, 100_000) as f32));
    Some((at, size))
}

/// Where each plugin window was left, as remembered for the character.
pub(super) fn window_places(host: &PluginHost) -> pyreal_plugin_ui::Places {
    host.windows()
        .into_iter()
        .filter_map(|(plugin, window, _)| {
            let (at, _) = kept(host, &plugin, &window)?;
            Some(((plugin, window), at))
        })
        .collect()
}

/// The size the player left each plugin window at, frame and all, as remembered for the
/// character (layout units).
pub(super) fn window_sizes(host: &PluginHost) -> pyreal_plugin_ui::Sizes {
    host.windows()
        .into_iter()
        .filter_map(|(plugin, window, _)| {
            let (_, size) = kept(host, &plugin, &window)?;
            Some(((plugin, window), size?))
        })
        .collect()
}

/// Remember where the player left the plugin windows (and the size they gave each) and the bar
/// (and the width they gave it), with the character.
pub(super) fn remember_places(
    host: &mut PluginHost,
    places: &[pyreal_plugin_ui::Place],
    sizes: &[pyreal_plugin_ui::Size],
    bar: Option<pyreal_plugin_ui::BarPlace>,
) {
    let whole = |v: f32| i64::from(pyreal_primitives::num::to_i32(v.round()));
    let v = |(x, y): (f32, f32)| {
        pyreal_plugin_api::Value::map()
            .with("x", whole(x))
            .with("y", whole(y))
    };
    for (key, at) in places {
        let mut place = v(*at);
        if let Some((_, (w, h))) = sizes.iter().find(|(k, _)| k == key) {
            place = place.with("w", whole(*w)).with("h", whole(*h));
        }
        host.remember(&format!("at/{}/{}", key.0, key.1), place);
    }
    if let Some(bar) = bar {
        let mut place = v(bar.at);
        if let Some(w) = bar.width {
            place = place.with("w", whole(w));
        }
        host.remember("bar", place);
    }
}

/// How often a window's tree is shown afresh at most, a second: a plugin changing it faster has
/// its changes shown together, the latest each time.
pub(crate) const SHOWN_A_SECOND: f64 = 30.0;

/// The plugin host's windows as the presentation keeps them: each window's copy made again only
/// when the window changes, and its tree at most [`SHOWN_A_SECOND`] times a second, so a frame
/// hands the presentation the trees and pictures it already has.
#[derive(Debug, Default)]
pub(crate) struct ViewCache {
    views: Vec<pyreal_plugin_ui::WindowView>,
    /// When each window's copy was last made, by `(plugin, window)`, on the frame clock.
    made: std::collections::HashMap<(String, String), f64>,
}

impl ViewCache {
    /// Every window the host keeps now, in the host's order, at `now` on the frame clock.
    pub(crate) fn refresh(
        &mut self,
        host: &PluginHost,
        now: f64,
    ) -> Vec<pyreal_plugin_ui::WindowView> {
        let mut kept = std::mem::take(&mut self.views);
        let was = std::mem::take(&mut self.made);
        let made = &mut self.made;
        self.views = host
            .windows()
            .into_iter()
            .map(|(plugin, window, w)| {
                let key = (plugin.clone(), window.clone());
                let was_made = was.get(&key).copied();
                // A new tree waits while the last was made too lately; a window opened, closed,
                // sized, rolled up or shown whole again is shown at once.
                let old = kept
                    .iter()
                    .position(|v| v.plugin == plugin && v.window == window)
                    .map(|i| kept.swap_remove(i))
                    .filter(|v| {
                        v.open == w.open
                            && v.size == w.size
                            && v.by_player == w.by_player
                            && v.minimized == w.minimized
                            && (v.revision == w.revision
                                || was_made.is_some_and(|t| now - t < 1.0 / SHOWN_A_SECOND))
                    });
                made.insert(
                    key,
                    if old.is_some() {
                        was_made.unwrap_or(now)
                    } else {
                        now
                    },
                );
                old.unwrap_or_else(|| pyreal_plugin_ui::WindowView {
                    tier: if PluginHost::is_host_window(&plugin, &window) {
                        pyreal_plugin_ui::Tier::Host
                    } else {
                        pyreal_plugin_ui::Tier::Plugin
                    },
                    images: pyreal_plugin_ui::image_sources(&w.tree)
                        .into_iter()
                        .filter_map(|src| {
                            let (bytes, hash) = host.image(&plugin, &src)?;
                            Some(pyreal_plugin_ui::Picture {
                                src,
                                bytes: std::sync::Arc::from(bytes),
                                hash,
                            })
                        })
                        .collect(),
                    tree: std::sync::Arc::new(w.tree.clone()),
                    open: w.open,
                    revision: w.revision,
                    size: w.size,
                    by_player: w.by_player,
                    minimized: w.minimized,
                    plugin,
                    window,
                })
            })
            .collect();
        self.views.clone()
    }
}

/// The installed plugin host, if any.
pub(super) fn host_mut<'a, H: Host>(cx: &'a mut Cx<'_, H>) -> Option<&'a mut PluginHost> {
    cx.frame_hook_mut()
        .and_then(|h| h.as_any_mut().downcast_mut::<PluginHook>())
        .map(|h| &mut h.host)
}

impl<H: Host> ClientShell<H> {
    /// Each frame: what the player did on the plugin windows since the last frame, the windows,
    /// bar and marks to draw now, the player's answer to the host's dialog for a file, and the
    /// dialog to show now, in the interface's own top tier.
    pub(super) fn follow_plugins(&mut self, cx: &mut Cx<'_, H>) {
        self.seat_plugins_in_horizon(cx);
        self.follow_low_power(cx);
        self.follow_immediate(cx);
        self.report_drag(cx);
        self.follow_drags(cx);
        let places = self
            .horizon
            .ui
            .as_ref()
            .and_then(|ui| ui.ui.plugin_places());
        cx.set_hook_map_places(places);
        self.serve_plugin_keys(cx);
        // The player's picks for the plugins, and the keys given to their commands.
        let picks = cx.take_plugin_picks();
        let keys = cx.take_plugin_command_keys();
        if let Some(host) = host_mut(cx) {
            for object in picks {
                host.world_pick(object);
            }
            for index in keys {
                host.press_command_key(index);
            }
        }
        self.follow_vision(cx);
        let Some(host) = host_mut(cx) else {
            if let Some(ui) = self.horizon.ui.as_mut() {
                ui.set_host_question(None);
            }
            return;
        };
        let Some(ui) = self.horizon.ui.as_mut() else {
            host.set_windows_shown(false);
            return;
        };
        host.set_windows_shown(true);
        for (page, open) in host.take_page_requests() {
            ui.set_retail_page(&page, open);
        }
        host.set_retail_pages(ui.retail_pages());
        if let Some(reply) = ui.take_host_reply() {
            if let Err(e) = host.reply(&reply) {
                tracing::debug!("an answer to the plugin host's question went nowhere: {e}");
            }
        }
        ui.set_host_question(host.question());
    }

    /// Each frame: the plugins' windows of their own drawing, their textures uploaded and their
    /// frames lowered for this frame's overlay; what a plugin copied goes on the clipboard.
    fn follow_immediate(&mut self, cx: &mut Cx<'_, H>) {
        let size = cx.present().size();
        let windows = cx.popouts();
        let mut ui = self.horizon.ui.as_mut();
        let (changes, copied) = match host_mut(cx) {
            Some(host) => {
                let immediate = &mut self.plugins.immediate;
                if let Some(ui) = ui.as_deref_mut() {
                    host.cover_script_windows(ui.asks_player());
                    host.offer_script_popouts(ui.script_popouts_offered());
                    immediate.hear(host, ui.take_script_pane_events(), &windows);
                    let strips = host.script_strips().into_iter().filter(|s| !s.out);
                    let view = |s| super::scripts::strip_view(s, (0.0, 0.0), 1.0);
                    ui.set_script_strips(strips.map(view).collect());
                }
                let changes = immediate.frame(host, size);
                if let Some(ui) = ui {
                    ui.set_script_panes(immediate.panes(host, &windows));
                }
                (changes, host.take_immediate_copies().pop())
            }
            None => {
                self.plugins.immediate.items.clear();
                (Vec::new(), None)
            }
        };
        super::plugin_immediate::ImmediateHost::apply(changes, cx.present_mut());
        if let Some(text) = copied {
            use crate::clipboard::HostClipboard;
            if let Err(e) = self.shared.host_clipboard.set_text(&text) {
                tracing::debug!("a plugin's copy did not reach the clipboard: {e:?}");
            }
        }
    }

    /// The Horizon interface's share of the plugins: what the player did on their windows, HUDs
    /// and bar last frame goes to the host, where the player left them is remembered, and the
    /// windows, bar and marks to draw this frame are handed over.
    fn seat_plugins_in_horizon(&mut self, cx: &mut Cx<'_, H>) {
        let marks = plugin_marks(cx, &mut self.plugins.occlusion);
        let now = cx.now();
        let Some(ui) = self.horizon.ui.as_mut() else {
            return;
        };
        let Some(host) = host_mut(cx) else {
            let _ = ui.take_plugin_inputs();
            ui.set_plugins(pyreal_horizon::ui::plugins::PluginFrame::default());
            ui.set_retail_ui(&[]);
            ui.set_world_policy(&pyreal_plugin_api::WorldPolicy::unpublished());
            ui.set_policy_origin(&pyreal_plugin_api::PolicyOrigin::unpublished());
            ui.set_target_weakness(None);
            // No engine to run them: the switches go back off.
            let _ = ui.take_player_input();
            let _ = ui.take_combat_requests();
            super::loot_editor::refuse(ui);
            if ui.items_wanted() {
                ui.set_items_view(pyreal_horizon::ui::panels::item_rules::ItemsView::default());
            }
            let _ = ui.take_player_shop_requests();
            let _ = ui.take_plugin_places_forgotten();
            ui.set_player_shop(None, now);
            if !ui.take_automation_requests().is_empty() || self.automation.has_shown() {
                self.automation = super::automation::AutomationSurface::default();
                ui.set_automation(
                    pyreal_horizon::ui::panels::automation::AutomationView::default(),
                );
            }
            return;
        };
        // The world's policy also says which of the client's own features it turns off.
        ui.set_world_policy(host.policy());
        ui.set_policy_origin(host.policy_origin());
        // RynthSuite is listed with the plugins; its switch there is Enable RynthSuite.
        for (id, on) in host.take_built_in_asks() {
            ui.apply_settings(&[(id.to_owned(), on.to_string())]);
        }
        host.set_automations_allowed(ui.automations_allowed());
        host.set_built_in(&[pyreal_plugin_host::BuiltIn {
            id: pyreal_horizon::options::RYNTHSUITE_KEY,
            name: "RynthSuite",
            about: pyreal_horizon::ui::panels::options::RYNTHSUITE_NOTE,
            on: ui.automations_allowed(),
        }]);
        // The automation engine: the player's presses and the windows' requests go to it, and
        // its status comes back to the windows. Presses here only say the player is at the
        // keyboard; the hold comes from the player's movement, at the frame.
        let input = ui.take_player_input();
        if input.deed {
            host.note_automation_input(pyreal_automation::InputKind::Action);
        } else if input.world_click {
            host.note_automation_input(pyreal_automation::InputKind::WorldClick);
        } else if input.pressed {
            host.note_automation_input(pyreal_automation::InputKind::Other);
        }
        for r in ui.take_automation_requests() {
            match super::automation::ask_of(r) {
                super::automation::ToEngine::Ask(a) => host.ask_automation(a),
                super::automation::ToEngine::Setting(f, key, value) => {
                    host.set_automation_option(f, key, &value);
                }
                super::automation::ToEngine::Loot(c) => host.set_automation_loot(c),
                super::automation::ToEngine::Heal(key, value) => {
                    host.set_automation_heal(key, &value);
                }
                super::automation::ToEngine::BuffProfile(name) => {
                    host.set_automation_buff_profile(&name);
                }
                super::automation::ToEngine::Meta(a) => {
                    let _ = host.meta_ask(a);
                }
                super::automation::ToEngine::MetaSchedule(c) => {
                    let _ = host.meta_schedule_cmd(super::meta_edit::schedule_cmd(c));
                }
                super::automation::ToEngine::Items(c) => host.set_item_lists(c),
                super::automation::ToEngine::Word(words) => host.automation_word(words),
                super::automation::ToEngine::CheckGear => host.check_gear(),
                super::automation::ToEngine::CloseCastWarning => host.close_cast_warning(),
                super::automation::ToEngine::PluginPanel => host.show_panel(),
                super::automation::ToEngine::NavStart => host.start_navigation(),
                super::automation::ToEngine::Sort(ask) => host.sort_ask(ask),
                super::automation::ToEngine::Knob(key, value) => {
                    host.set_automation_knob(key, &value);
                    // The window is told what the engine holds now, refused or held in range.
                    self.automation.forget_knobs();
                }
                super::automation::ToEngine::MetasFolder => {
                    if let Some(dir) = host.meta_view().and_then(|v| v.folder) {
                        let _ = std::fs::create_dir_all(&dir);
                        pyreal_client_runtime::hitch::open_folder(&dir);
                    }
                }
                super::automation::ToEngine::NamedFolder(kind) => {
                    if let Some(dir) = host.named_folder(kind) {
                        let _ = std::fs::create_dir_all(&dir);
                        pyreal_client_runtime::hitch::open_folder(&dir);
                    }
                }
                super::automation::ToEngine::ImportProfile(file, text) => {
                    host.import_profile(file, text);
                }
                super::automation::ToEngine::Named(kind, act) => {
                    // A layout saved is the HUD and the panel as they are; one loaded is put
                    // in place and kept in their own files.
                    let now = (kind == super::automation::NamedFile::Layout).then(|| {
                        let (hud, panel) = ui.layout_now();
                        super::automation::LayoutDoc { hud, panel }
                    });
                    if let Some(l) = host.named_file(kind, act, now.as_ref()) {
                        ui.set_layout(&l.hud, &l.panel);
                    }
                }
            }
        }
        for r in ui.take_combat_requests() {
            super::automation::combat_request(host, r);
        }
        let imported = host.take_imported_display();
        if !imported.is_empty() {
            ui.set_imported_marks(imported);
        }
        // A run of Keep Hunting While I Am Away that ended without the player shows its report.
        if let Some(r) = host.take_away_report() {
            ui.show_away_report(Some(super::automation::report_view(&r)));
        }
        // RynthLua's window.
        self.scripts.carry(host, ui);
        // The Loot Editor: its file requests and tests, their answers.
        super::loot_editor::carry(host, ui);
        host.show_combat_page(ui.automation_combat_shown());
        if let Some(names) = ui.monster_facts_wanted() {
            if let Some(n) = host.automation() {
                ui.set_monster_facts(super::automation::monster_facts(n, &names));
            }
        }
        // The Navigation window, while open: the route open in the route editor.
        if ui.navigation_shown() {
            if let Some(n) = host.automation() {
                ui.set_navigation(super::navigation::nav_view(n));
            }
        }
        // The Items window's lists, while it is open.
        if ui.items_wanted() {
            ui.set_items_view(
                host.automation()
                    .map(super::automation::item_lists_view)
                    .unwrap_or_default(),
            );
        }
        // The weakness table's rows: the selected creature's for its tooltip, and the Spawns
        // tab's chosen creature's.
        ui.set_target_weakness(host.selected_weakness());
        if let Some(name) = ui.chosen_monster().map(str::to_owned) {
            let words = host.weakness_words(&name);
            ui.set_monster_weakness(&name, words);
        }
        // The marks of the items carried go to automation, and a tidy Auto-Loot asks for comes
        // back to the inventory's own.
        let character = host.automation().map(|n| n.character.clone());
        if let Some(character) = character {
            let (serial, marks) = ui.automation_marks();
            if self.automation.marks_due(&character, serial) {
                let marks = marks
                    .iter()
                    .map(|(id, m)| (*id, super::automation::mark_of(*m)))
                    .collect();
                host.set_automation_marks(marks);
            }
        }
        let junk = host.take_automation_junk();
        if !junk.is_empty() {
            ui.mark_junk(&junk);
        }
        if host.take_automation_tidy() {
            ui.ask_tidy();
        }
        // RynthAi's /ra pets: the Items window at its Pets section.
        if let Some(how) = host.take_pets_window() {
            ui.pets_window(&how);
        }
        // RynthAi's /ra tradeshop: its window open or closed.
        if let Some(open) = host.take_trade_shop_window() {
            ui.trade_shop_window(open);
        }
        // RynthAi's /ra gear: its window open or closed.
        if let Some(open) = host.take_gear_window() {
            ui.gear_window(open);
        }
        host.show_gear(ui.gear_shown());
        host.show_dirty_fighting(ui.dirty_fighting_shown());
        // RynthAi's /ra camp panel: its window open, or closed again.
        if host.take_camp_window() {
            ui.camp_window();
        }
        host.show_camp(ui.camp_shown());
        // RynthSort's /rsort, and its window left open the last time.
        if let Some(how) = host.take_sort_window() {
            use pyreal_plugin_host::automation::rynth_sort::WindowAsk;
            ui.rynth_sort_window(how == WindowAsk::Toggle);
        }
        host.set_sort_shown(ui.rynth_sort_shown());
        ui.rynth_oracle(host.take_oracle_words(), host.suite_root().as_deref());
        // /ra find, ginv, translate, mobwhere, xp and why, sent from a button, a key or a meta.
        for line in host.take_window_lines() {
            ui.ui.hud.log.window_word(&line);
        }
        // RynthAi's /ra ammo show. Its Crafting tab's Ammo part is on the Settings window's
        // Combat tab.
        if host.take_ammo_window() {
            ui.ammo_window();
        }
        let moved = host.take_automation_moved_out();
        if !moved.is_empty() {
            ui.note_automation_moved(&moved);
        }
        self.automation.set_meta_shown(ui.meta_shown());
        match host.automation() {
            Some(n) => {
                if let Some(v) = self.automation.view(n) {
                    ui.set_automation(v);
                }
            }
            None if self.automation.has_shown() => {
                self.automation = super::automation::AutomationSurface::default();
                ui.set_automation(
                    pyreal_horizon::ui::panels::automation::AutomationView::default(),
                );
            }
            None => {}
        }
        // The buyer's Player Shop window: Buy sends one tell, closing it forgets the shop.
        for r in ui.take_player_shop_requests() {
            use pyreal_horizon::ui::panels::shop::PlayerShopRequest;
            match r {
                PlayerShopRequest::Buy { number, count } => {
                    let _ = host.shop_window_buy(number, count);
                }
                PlayerShopRequest::Refresh => host.refresh_shop_window(),
                PlayerShopRequest::Close => host.close_shop_window(),
            }
        }
        ui.set_player_shop(
            host.shop_window()
                .as_ref()
                .map(super::automation::player_shop_view),
            now,
        );
        for input in ui.take_plugin_inputs() {
            deliver(host, input);
        }
        // The game's panels a plugin hides or moves, as Horizon has them.
        #[allow(clippy::cast_precision_loss)]
        let asked: Vec<pyreal_horizon::retail_ui::Ask> = host
            .retail_ui()
            .into_iter()
            .map(|(panel, _, hidden, at)| pyreal_horizon::retail_ui::Ask {
                panel,
                hidden,
                at: at.map(|(x, y)| (x as f32, y as f32)),
            })
            .collect();
        ui.set_retail_ui(&asked);
        if ui.take_plugin_places_forgotten() {
            host.forget_window_places();
        }
        let (places, sizes, bar) = ui.plugin_places();
        remember_places(host, &places, &sizes, bar);
        for ((plugin, window), (x, y)) in window_places(host) {
            ui.plugin_place_hint(&plugin, &window, x, y);
        }
        for ((plugin, window), (w, h)) in window_sizes(host) {
            ui.plugin_size_hint(&plugin, &window, w, h);
        }
        let views = self.plugins.views.refresh(host, now);
        let frame = pyreal_horizon::ui::plugins::PluginFrame {
            views,
            bar: bar_items(host),
            bar_at: bar_at(host),
            marks,
            commands: host
                .commands()
                .into_iter()
                .map(|c| pyreal_horizon::ui::plugins::PluginCommandEntry {
                    plugin: c.plugin,
                    verb: c.verb,
                    help: c.help,
                })
                .collect(),
            huds_unlocked: host.huds_unlocked(),
        };
        ui.set_plugins(frame);
    }

    /// The plugins' marks in the world: a world marker's dot, a shape's outline and each plugin's
    /// batch of filled triangles, drawn by the world against its depth under whichever interface is
    /// shown; the plugins' paths and a shown
    /// journey's trail, drawn through the world; and the journey's end, marked as a selection is.
    pub(super) fn plugin_world_marks(&mut self, cx: &mut Cx<'_, H>) {
        use pyreal_client_contract::overlay::{OverlaySpace, OverlayTexture, PathLook};
        use pyreal_horizon::trail;
        use pyreal_plugin_host::overlay::{Kind, ShapeKind};
        let mut marks = Vec::new();
        let mut fills = Vec::new();
        let (mut trails, mut goals, mut time) = (Vec::new(), Vec::new(), 0.0);
        // The plugins' paths: each line, its style, and its picture (its texture and width over
        // height); and the pictures new this frame, decoded, to upload.
        let mut paths = Vec::new();
        let mut new_pictures = Vec::new();
        let host = cx
            .frame_hook()
            .and_then(|h| h.as_any().downcast_ref::<PluginHook>())
            .map(|h| &h.host);
        if let Some(host) = host {
            let core = &*cx;
            let mark = |points: &[pyreal_primitives::Position],
                        (of, over): (Option<ObjectId>, f32),
                        (color, width): (u32, i32),
                        on_top| {
                let points: Vec<[f32; 3]> = points
                    .iter()
                    .filter_map(|place| core.render_point(&PlaceMark { place, of, over }))
                    .collect();
                #[allow(clippy::cast_precision_loss)] // 1 to 6 pixels
                (!points.is_empty()).then_some(crate::present::WorldMark {
                    points,
                    color: 0xFF00_0000 | (color & 0x00FF_FFFF),
                    width: width as f32,
                    on_top,
                })
            };
            time = host.overlays().time;
            // Each plugin's batch of world drawing, as filled triangles in the drawing's space.
            let place = |p: &pyreal_primitives::Position| core.render_point(&PlaceMark::at(p));
            fills = host
                .batches()
                .iter()
                .map(|(_, b)| crate::present::WorldFill {
                    vertices: b.triangles(&place),
                    on_top: b.on_top,
                })
                .filter(|f| !f.vertices.is_empty())
                .collect();
            for m in &host.overlays().markers {
                match m.kind {
                    Kind::World => {
                        let Some(at) = m.at else { continue };
                        marks.extend(mark(&[at], (m.object, MARKER_RISE), (m.color, 6), m.on_top));
                    }
                    Kind::Shape if m.shape == Some(ShapeKind::Trail) => {
                        // How strongly it is drawn, coming in or going out: its colour's top byte,
                        // none there meaning fully.
                        let strength = match m.color >> 24 {
                            0 => 1.0,
                            #[allow(clippy::cast_precision_loss)] // 1 to 255
                            a => a as f32 / 255.0,
                        };
                        trails.push((m.path.clone(), (strength, m.along)));
                    }
                    Kind::Shape if m.shape == Some(ShapeKind::Goal) => {
                        goals.extend(m.at);
                    }
                    Kind::Shape if m.shape == Some(ShapeKind::Path) => {
                        let Some(style) = &m.style else { continue };
                        let picture = match &style.look {
                            PathLook::Image(name) => {
                                let Some((bytes, hash)) = host.image(&m.plugin, name) else {
                                    continue;
                                };
                                let aspect = match self.plugins.path_pictures.get(&hash) {
                                    Some(known) => *known,
                                    None => {
                                        let decoded = pyreal_ui_kit::pieces::decode_png(bytes).ok();
                                        #[allow(clippy::cast_precision_loss)] // within 1,024
                                        let aspect = decoded
                                            .as_ref()
                                            .filter(|i| i.width > 0 && i.height > 0)
                                            .map(|i| i.width as f32 / i.height as f32);
                                        self.plugins.path_pictures.insert(hash, aspect);
                                        new_pictures.extend(decoded.map(|i| (hash, i)));
                                        aspect
                                    }
                                };
                                let Some(aspect) = aspect else { continue };
                                let texture = OverlayTexture {
                                    space: OverlaySpace::Local,
                                    key: hash,
                                };
                                (texture, aspect)
                            }
                            look => (
                                trail::look_texture(look).unwrap_or(trail::WISP_TEXTURE),
                                1.0,
                            ),
                        };
                        // How strongly it is drawn, coming in or going out: its colour's top byte,
                        // none there meaning fully.
                        let strength = match m.color >> 24 {
                            0 => 1.0,
                            #[allow(clippy::cast_precision_loss)] // 1 to 255
                            a => a as f32 / 255.0,
                        };
                        paths.push((m.path.clone(), style.clone(), picture, (strength, m.along)));
                    }
                    Kind::Shape if m.shape != Some(ShapeKind::Text) => {
                        marks.extend(mark(&m.path, (None, 0.0), (m.color, m.width), m.on_top));
                    }
                    _ => {}
                }
            }
        }
        cx.present_mut().set_world_marks(marks);
        cx.present_mut().set_world_fills(fills);
        let (present, ws) = cx.present_with_world();
        // The wisp leaves the body at its middle: the player's height, as its setup and scale
        // stand it.
        let height = ws
            .and_then(|ws| ws.objects.get(&ws.player_object?))
            .and_then(|o| {
                let driver = o.sim.driver.borrow();
                let parts = &driver.part_array;
                parts.setup.as_ref().map(|s| s.height * parts.scale.z)
            })
            .filter(|h| *h > 0.1)
            .unwrap_or(trail::BODY_HEIGHT);
        let wanted = !trails.is_empty() || !goals.is_empty() || !paths.is_empty();
        if wanted && !self.plugins.trail_uploaded {
            self.plugins.trail_uploaded = true;
            for (texture, picture) in trail::pictures() {
                if let Err(e) = present.overlay_upload(texture, &picture) {
                    self.plugins.trail_uploaded = false;
                    tracing::warn!("a journey's trail: {e}");
                }
            }
        }
        // The wisp's picture, drawn here, is square.
        let aspect = 1.0;
        let (step, between) = (
            pyreal_plugin_host::trail::TRAIL_STEP,
            pyreal_plugin_host::trail::between,
        );
        let mut bands: Vec<_> = trails
            .iter()
            .map(|(line, strength)| {
                trail::wisp(line, step, height, time, aspect, *strength, between)
            })
            .collect();
        bands.extend(trails.iter().flat_map(|(line, (strength, _))| {
            trail::motes(line, step, height, time, *strength, between)
        }));
        // The plugins' paths: a glow in the wisp's own picture, at that picture's shape.
        bands.extend(
            paths
                .iter()
                .map(|(line, style, (texture, shape), strength)| {
                    let shape = if *texture == trail::WISP_TEXTURE {
                        aspect
                    } else {
                        *shape
                    };
                    trail::path_band(
                        line, step, style, height, time, *texture, shape, *strength, between,
                    )
                }),
        );
        for (hash, image) in new_pictures {
            let picture = pyreal_primitives::TextureData {
                width: image.width,
                height: image.height,
                format: pyreal_primitives::TextureFormat::Bgra8,
                levels: vec![image.bgra],
            };
            let key = OverlayTexture {
                space: OverlaySpace::Local,
                key: hash,
            };
            if let Err(e) = present.overlay_upload(key, &picture) {
                self.plugins.path_pictures.remove(&hash);
                tracing::warn!("a plugin's path picture: {e}");
            }
        }
        bands.extend(goals.iter().map(|g| trail::goal_arrow(*g, time)));
        let ground: Vec<_> = goals.iter().map(|g| trail::goal_ring(*g, time)).collect();
        present.set_ground_marks(&ground);
        present.set_world_bands(&bands);
    }
}

/// The plugins' marks this frame: their labels, floating text
/// and nametags where their places fall in the game view, each tested at its anchor against the
/// depth the world left there and decluttered nearest first; a blip for the radar (heading up, in
/// metres, within the radar's range); points and lines for the map; and the arrow toward its
/// target. The depths asked for come back a frame or two later, to `occlusion`.
pub(super) fn plugin_marks<H: Host>(
    cx: &mut Cx<'_, H>,
    occlusion: &mut pyreal_plugin_ui::LabelOcclusion,
) -> pyreal_plugin_ui::Marks {
    use pyreal_plugin_host::overlay::{Kind, ShapeKind};
    use pyreal_plugin_host::places;
    use pyreal_plugin_ui::{declutter, ArrowMark, Glyph, LabelSpot, MapMark, Marks, RadarMark};
    if let Some((tag, depths)) = cx.present_mut().take_depth_probes() {
        occlusion.answer(tag, &depths);
    }
    let probing = cx.present().depth_probes_supported();
    // The anchors to probe this frame: the pixel, the label's key and its anchor's depth.
    let mut probes: Vec<((u32, u32), String, f32)> = Vec::new();
    let mut marks = Marks::default();
    // Labels that stand at places in the world: the spot, its colour and how strongly it is
    // drawn (a nametag fades at the end of its range).
    let mut spots: Vec<(LabelSpot, u32, f64)> = Vec::new();
    {
        let core = &*cx;
        let host = core
            .frame_hook()
            .and_then(|h| h.as_any().downcast_ref::<PluginHook>())
            .map(|h| &h.host);
        if let Some(host) = host {
            let ov = host.overlays();
            marks.radar_range = ov.player.map_or(0.0, |me| {
                pyreal_client_contract::radar::radar_range(places::outdoors(me.cell))
            });
            // Each label is tested once, at its anchor, against the depth the world left there, and
            // is shown or hidden whole. `key` names it from one frame to the next; `toward` is how
            // far nearer the camera than its place it is tested, so a nametag clears the object it
            // names; `rank` puts a plugin's own text before nametags.
            let mut label = |m: &pyreal_plugin_host::OverlayView,
                             spot: PlaceMark<'_>,
                             (rank, toward): (u8, f32),
                             dy: i32| {
                if m.label.is_empty() {
                    return;
                }
                let Some((x, y, depth)) = core.screen_point_depth(&spot, toward) else {
                    return;
                };
                let key = format!("{}#{}#{}", m.plugin, m.id, m.object.map_or(0, |o| o.0));
                if probing && !m.on_top {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // LINT-OK: a pixel inside the game view.
                    probes.push(((x.max(0.0) as u32, y.max(0.0) as u32), key.clone(), depth));
                    if !occlusion.visible(&key) {
                        return;
                    }
                }
                let distance = ov
                    .player
                    .map_or(0.0, |me| places::distance(&me, spot.place));
                let strength = m.reach.map_or(1.0, |r| {
                    pyreal_plugin_host::overlay::nametag_strength(distance, r)
                });
                spots.push((
                    LabelSpot {
                        x: pyreal_primitives::num::to_i32(x),
                        y: pyreal_primitives::num::to_i32(y) + dy,
                        text: m.label.clone(),
                        distance,
                        rank,
                    },
                    m.color,
                    strength,
                ));
            };
            for m in &ov.markers {
                match m.kind {
                    Kind::World => {
                        let Some(at) = m.at else { continue };
                        let spot = PlaceMark {
                            place: &at,
                            of: m.object,
                            over: MARKER_RISE,
                        };
                        label(m, spot, (2, 0.5), -20);
                    }
                    Kind::Radar => {
                        let (Some(me), Some(at)) = (ov.player, m.at) else {
                            continue;
                        };
                        let range = f64::from(pyreal_client_contract::radar::radar_range(
                            places::outdoors(me.cell),
                        ));
                        let d = places::ground_distance(&me, &at);
                        if d >= range {
                            continue;
                        }
                        let turn = places::turn(places::heading(&me), places::bearing(&me, &at))
                            .to_radians();
                        #[allow(clippy::cast_possible_truncation)]
                        // LINT-OK: metres within a radar's range.
                        marks.radar.push(RadarMark {
                            right: (pyreal_primitives::num::math::sin(turn) * d) as f32,
                            ahead: (pyreal_primitives::num::math::cos(turn) * d) as f32,
                            color: m.color,
                        });
                    }
                    Kind::Map => marks.map.push(MapMark {
                        points: m.points.iter().filter_map(places::coords).collect(),
                        line: m.line,
                        label: m.label.clone(),
                        color: m.color,
                    }),
                    Kind::Shape if m.shape == Some(ShapeKind::Text) => {
                        let Some(at) = m.at else { continue };
                        label(m, PlaceMark::on(&at, m.object), (2, 0.5), 0);
                    }
                    Kind::Shape => {
                        if let Some(first) = m.path.first() {
                            label(m, PlaceMark::at(first), (2, 0.5), -16);
                        }
                    }
                    Kind::Nametag => {
                        let Some(at) = m.at else { continue };
                        label(m, PlaceMark::on(&at, m.object), (1, 3.0), 0);
                    }
                    Kind::Nametags => {}
                    Kind::Arrow => {
                        if let Some((turn, distance)) = ov.arrow_of(m) {
                            marks.arrow = Some(ArrowMark {
                                turn,
                                distance,
                                label: m.label.clone(),
                                color: m.color,
                            });
                        }
                    }
                }
            }
        }
    }
    let placed: Vec<LabelSpot> = spots.iter().map(|(s, _, _)| s.clone()).collect();
    marks.labels = declutter(&placed)
        .into_iter()
        .filter_map(|(i, alpha)| {
            let (s, color, strength) = &spots[i];
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: an alpha from 0 to 255.
            let alpha = (f64::from(alpha) * strength).round() as u32;
            (alpha > 0).then(|| Glyph::Label {
                x: s.x,
                y: s.y,
                text: s.text.clone(),
                color: (alpha << 24) | (color & 0x00FF_FFFF),
            })
        })
        .collect();
    if !probes.is_empty() {
        let (pixels, labels): (Vec<_>, Vec<_>) = probes
            .into_iter()
            .map(|(pixel, key, depth)| (pixel, (key, depth)))
            .unzip();
        let tag = occlusion.ask(labels);
        cx.present_mut().request_depth_probes(tag, pixels);
    }
    marks
}

/// A key a plugin's hotkey asks for, pressed with its Ctrl, Shift and Alt: its command runs, and the key goes no further. Ctrl, Shift and Alt are followed here; a key
/// pressed while the player types in a text box is the text box's, and while the client's own
/// question is up no plugin's hotkey runs.
pub(super) fn plugin_hotkey<H: Host>(
    cx: &mut Cx<'_, H>,
    shell: &mut ClientShell<H>,
    key: pyreal_input::keys::Key,
    pressed: bool,
) -> bool {
    let vk = key.virtual_key;
    let m = &mut shell.plugins.modifiers;
    match vk {
        0x11 | 0xA2 | 0xA3 => m.0 = pressed,
        0x10 | 0xA0 | 0xA1 => m.1 = pressed,
        0x12 | 0xA4 | 0xA5 => m.2 = pressed,
        _ => {}
    }
    if !pressed {
        return false;
    }
    // The key's name as a hotkey spells it.
    let name = match vk {
        0x30..=0x39 | 0x41..=0x5A => {
            char::from_u32(u32::try_from(vk).unwrap_or(0)).map(|c| c.to_string())
        }
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => None,
    };
    let Some(name) = name else {
        return false;
    };
    let (ctrl, shift, alt) = *m;
    if !(ctrl || alt) {
        return false;
    }
    if shell
        .horizon
        .ui
        .as_ref()
        .is_some_and(|ui| ui.ui.typing() || ui.host_question().is_some())
    {
        return false;
    }
    let Some(host) = host_mut(cx) else {
        return false;
    };
    let hit = host.hotkeys().into_iter().find(|h| {
        h.key
            .as_deref()
            .and_then(pyreal_plugin_api::ui::chord)
            .is_some_and(|c| c == (ctrl, shift, alt, name.clone()))
    });
    match hit {
        Some(h) => host.press_hotkey(&h.plugin, &h.node).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use pyreal_plugin_api::HostCapability;
    use pyreal_plugin_host::{HostConfig, MemoryStorage, PluginHost, StaticSource};

    /// A host with no plugin, its memory of the interface's places empty.
    fn host() -> PluginHost {
        PluginHost::new(
            HostConfig::new("dereth-test", vec![HostCapability::Core]),
            Box::new(pyreal_plugin_lua::LuauEngine),
            Box::new(StaticSource {
                packages: Vec::new(),
            }),
            Box::new(MemoryStorage::default()),
        )
    }

    /// Where the player left a plugin window and the size they gave it, and where they left the
    /// plugin bar and the width they gave it, are remembered with the character and given back
    /// as they were left.
    #[test]
    fn a_windows_place_and_size_and_the_bars_place_and_width_are_given_back_as_left() {
        let mut host = host();
        let key = ("test.kept".to_owned(), "main".to_owned());
        super::remember_places(
            &mut host,
            &[(key.clone(), (120.0, 80.0))],
            &[(key.clone(), (420.0, 260.0))],
            Some(pyreal_plugin_ui::BarPlace {
                at: (16.0, 640.0),
                width: Some(300.0),
            }),
        );
        assert_eq!(
            super::kept(&host, &key.0, &key.1),
            Some(((120.0, 80.0), Some((420.0, 260.0))))
        );
        let bar = pyreal_plugin_ui::BarPlace {
            at: (16.0, 640.0),
            width: Some(300.0),
        };
        assert_eq!(super::bar_at(&host), bar);
        // Forgotten, as Reset Layout asks; the bar stays.
        host.forget_window_places();
        assert_eq!(super::kept(&host, &key.0, &key.1), None);
        assert_eq!(super::bar_at(&host), bar);
    }
}
