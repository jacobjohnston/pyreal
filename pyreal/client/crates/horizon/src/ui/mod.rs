//! The interface: the pre-game screens (title, data centre and world select, lobby) and the
//! in-game HUD and windows, drawn from the interface's own art.
//!
//! It is an immediate-mode interface: every frame the current screen is drawn from the game's
//! state ([`game::GameState`], taken by the shell from the runtime) and this frame's input
//! ([`input::InputFrame`]), and what the player did comes back as requests the shell hands to the
//! runtime ([`Outcome`]).

pub mod activity;
pub mod appraisals;
pub mod auto_assess;
pub mod awareness;
pub mod channels;
pub mod chat;
pub mod clients;
pub mod colours;
pub mod combat_numbers;
pub mod command_suggestions;
pub mod corpse;
pub mod creation;
pub mod death_recap;
pub mod discovery;
pub mod dungeon;
mod dungeon_close;
pub mod dungeon_lookup;
pub mod dungeon_marks;
pub mod dungeon_met;
pub mod dungeon_paint;
pub mod dungeon_view;
pub mod edit;
pub mod exploration;
pub mod explore;
pub mod gains;
pub mod game;
pub mod hide;
pub mod hotkeys;
pub mod hud;
pub mod input;
pub mod item_notes;
pub mod kit;
pub mod layout;
pub mod low_health;
pub mod low_power;
pub mod monsters;
pub mod nav;
pub mod on_top;
#[cfg(feature = "tablet")]
mod orb;
pub mod paint;
pub mod panels;
pub mod paste_item;
pub mod plates;
pub mod plugins;
pub mod pregame;
pub mod procs;
pub mod quest_marks;
pub mod quiet;
pub mod receding;
pub mod release_notes;
pub mod scheme;
pub mod sense;
pub mod session_rates;
pub mod spawns;
pub mod spell_places;
pub mod surface;
#[cfg(feature = "tablet")]
pub mod touch;
pub mod travel;
pub mod turn;
pub mod waypoint;
#[cfg(feature = "tablet")]
pub mod wheel;
pub mod worlds;

use crate::art::AcArt as _;
use std::sync::Arc;

use pyreal_client_contract::pregame::CharacterAction;
use pyreal_client_contract::UiRequest;

use crate::art::Art;
use crate::draw::DrawList;
use crate::options::{HorizonOptions, StartScreen};

pub use pyreal_ui_kit::{narrow, wave};

/// The action that toggles between peace and the combat mode the wielded weapon calls for.
pub const ACTION_TOGGLE_COMBAT: u32 = 0x1000_005A;

/// An item or shortcut in hand: picked up by a press, a drag once the pointer moves.
#[derive(Debug, Clone)]
pub struct Drag {
    pub item: pyreal_primitives::ObjectId,
    /// The shortcut slot it was picked up from, if it is a shortcut.
    pub from_shortcut: Option<u32>,
    /// Its icon, drawn under the pointer when there is no better picture.
    pub icon: Option<u32>,
    /// What it is, for the picture that follows the pointer: the item, or the spell.
    pub look: Option<crate::ui::game::Item>,
    /// A spell's icon power and bitfield, for its composed icon.
    pub spell_look: Option<(u32, u32)>,
    /// Where the press was.
    pub origin: (f32, f32),
    /// The pointer has moved far enough for this to be a drag and not a click.
    pub active: bool,
    /// What a click (a release without a drag) asks for.
    pub on_click: Option<UiRequest>,
    /// A spell rather than an item: its id, and the spell bar slot it was picked up from.
    pub spell: Option<u32>,
    pub from_spell_slot: Option<(usize, usize)>,
    /// A spell component, its icon drawn as the component lists draw it.
    pub component: bool,
    /// One of the fighting stance's controls, picked up from the spellbook's Combat page: only a
    /// cross hotbar slot takes it.
    pub stance: Option<hud::cross::PowerAct>,
    /// A plugin's command, picked up from the spellbook's Plugins page: only a cross hotbar slot
    /// takes it.
    pub command: Option<hud::cross::PluginCommand>,
    /// A command button, picked up from its window or a shortcut bar slot.
    pub button: Option<panels::command_buttons::ButtonDrag>,
}

impl Drag {
    /// An item in hand that a drop on the world would give, put in or set down there.
    fn lands_in_world(&self) -> bool {
        self.active
            && self.from_shortcut.is_none()
            && self.spell.is_none()
            && self.button.is_none()
            && self.stance.is_none()
            && self.command.is_none()
    }
}

/// A spell bar slot: its tab and its slot.
pub type SpellSlot = (usize, usize);

/// How far the pointer must move, in pixels, before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 5.0;

/// Which screen is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// The player's worlds, signing in and the data files: the first screen, while the host
    /// offers them ([`crate::front_door`]).
    Worlds,
    /// Character select, the first screen without them.
    Lobby,
    /// A log-on has gone out; the world is loading.
    Entering,
    /// A new character is being made.
    Creation,
    Game,
    /// Explore mode: the world with no server, and its overlay.
    Explore,
}

/// What the player asked for this frame, for the shell to carry out.
#[derive(Debug, Default)]
pub struct Outcome {
    pub requests: Vec<UiRequest>,
    pub character_actions: Vec<CharacterAction>,
    /// What character creation asked for.
    pub chargen_actions: Vec<pyreal_client_contract::pregame::CharGenAction>,
    /// What the key bindings page asked of the input manager.
    pub key_requests: Vec<crate::ui::game::KeyRequest>,
    /// Chat lines typed, to go through the runtime's command interpreter.
    pub chat: Vec<String>,
    /// The client should close.
    pub quit: bool,
    /// Leave Low-Power Mode: its card's button was pressed.
    pub leave_low_power: bool,
    /// Log the character off.
    pub log_off: bool,
    /// End the session, back to the world list.
    pub log_out_session: bool,
    /// Actions to fire, as a key bound to them would (the action map's ids).
    pub actions: Vec<u32>,
    /// A setting changed: `(name, value)` in the preferences file's terms.
    pub settings: Vec<(String, String)>,
    /// The game's boxes answered: `(id, yes)`, OK counting as yes.
    pub answers: Vec<(u64, bool)>,
    /// The player's answer to the plugin host's question ([`game::GameState::host_question`]),
    /// with its id.
    pub host_reply: Option<pyreal_client_runtime::dialogs::HostReply>,
    /// Objects to select by name, from a script: the nearest on the radar with that name.
    pub select: Vec<String>,
    /// The spell whose details the spellbook shows.
    pub examine_spell: Option<u32>,
    /// The spell whose details the spell information window shows.
    pub identify_spell: Option<u32>,
    /// Open the chat line with this already typed (a tell to a friend).
    pub chat_prefill: Option<String>,
    /// Put this on the chat line after what is typed (Share Location).
    pub chat_paste: Option<String>,
    /// Put this item's line on the chat line at the caret (Paste to Chat).
    pub chat_item: Option<paste_item::Line>,
    /// A place clicked in a chat line, to set the waypoint to.
    pub waypoint_to: Option<(f64, f64)>,
    /// Actions to fire as a key tapped: pressed and let go.
    pub action_taps: Vec<u32>,
    /// Something to bind to a cross hotbar slot: the bind-to-hotbar notice comes up with it.
    pub bind_to_hotbar: Option<hud::cross::CrossBind>,
    /// A drop on a cross hotbar slot: the slot, and what it binds there.
    pub cross_bind: Option<(usize, hud::cross::CrossBind)>,
    /// A spell dropped by a drag: the spell, the spell bar slot it was picked up from, and the
    /// one it was dropped on.
    pub spell_place: Option<(u32, Option<SpellSlot>, Option<SpellSlot>)>,
    /// A command button dropped by a drag: its id, the bar slot it was picked up from, and the
    /// one it was dropped on.
    pub button_place: Option<(u32, Option<u32>, Option<u32>)>,
    /// A command button's line to ask about before it is sent.
    pub button_ask: Option<String>,
    /// An item shortcut dropped on a bar slot: the slot, and the one it was picked up from.
    pub item_on_bar: Option<(u32, Option<u32>)>,
    /// Where each drop on the world among the requests was let go, in order.
    pub drops_at: Vec<(f32, f32)>,
    /// Plugins' commands the player ran from a cross hotbar slot, `(plugin, verb)`.
    pub plugin_commands: Vec<(String, String)>,
    /// The book window was closed.
    pub book_closed: bool,
    /// What explore mode's overlay asked.
    pub explore: Vec<pyreal_client_runtime::explore::Ask>,
    /// An allegiance action to ask about: the action, the other player, the question's string
    /// token, and the name that fills it.
    pub allegiance_question: Option<(
        pyreal_client_contract::view::AllegianceAction,
        pyreal_primitives::ObjectId,
        &'static str,
        String,
    )>,
    /// The objects whose appraisals the interface reads next frame ([`appraisals`]).
    pub watch_appraisals: Vec<pyreal_primitives::ObjectId>,
    /// A tab's menu asked for Settings on the Chat page's rules.
    pub open_chat_rules: bool,
}

impl Outcome {
    /// A command button's `line` sent, or put to the player first when it is one that asks.
    pub fn send_button(&mut self, line: String, ask: bool) {
        if ask {
            self.button_ask = Some(line);
        } else {
            self.chat.push(line);
        }
    }
}

/// The interface's whole state.
#[derive(Debug)]
pub struct HorizonUi {
    pub art: Arc<Art>,
    pub options: HorizonOptions,
    /// The log's tabs, rules and channels left as the settings last held them, to see when they
    /// change.
    chat_seen: crate::chat_tabs::ChatTabs,
    rules_seen: crate::chat_rules::ChatRules,
    left_seen: std::collections::BTreeSet<channels::Channel>,
    pub screen: Screen,
    pub colours: colours::Colours,
    pub pregame: pregame::Pregame,
    pub hud: hud::Hud,
    pub windows: panels::Windows,
    /// Whether the window host can show panels in windows of their own ([`panels::popout`]).
    pub popouts_offered: bool,
    /// The popped-out windows' own shares of the interface.
    pub panes: panels::popout::Panes,
    /// Low-Power Mode's card: the last tells.
    pub low_power: low_power::CardMemory,
    /// The touch screen's controls.
    #[cfg(feature = "tablet")]
    pub touch: touch::Touch,
    /// Seconds since the interface came up.
    pub time: f64,
    /// A question of the game's or Pyreal's is on the screen: no script draws over it.
    pub asks_player: bool,
    /// Whether the interface has something Escape would close.
    pub wants_escape: bool,
    /// Where a drag could land last frame, and what a drop there asked for.
    pub drops: Vec<(crate::draw::Rect, Option<kit::Drop>)>,
    /// Whether the pointer is over something of the interface this frame.
    pub pointer_over_ui: bool,
    /// The world's places as the map names them, for the plugins: the list they were made from,
    /// and the places.
    plugin_places: Option<(Arc<Vec<panels::map::Place>>, PluginPlaces)>,
    /// Whether an item in hand is over the world, where the world's pick still follows the pointer.
    pub drag_over_world: bool,
    /// Whether a text box has the keyboard.
    pub text_focus: bool,
    preview_shown: bool,
    /// When the world came up, and how many of the scripted lines have been sent.
    in_world_since: Option<f64>,
    said: usize,
    /// What the player has in hand.
    pub drag: Option<Drag>,
    /// Where the plugin host's question's buttons were drawn last frame, first to last; none
    /// while it asks nothing.
    pub host_buttons: Vec<crate::draw::Rect>,
    /// The spell keys the game raised since the last frame, which the next frame's widgets see.
    pub magic_notices: Vec<pyreal_client_contract::view::MagicNotice>,
    /// Whether the player is off the ground, which refuses a log-off.
    pub airborne: bool,
    /// Whose buttons the last pad read has.
    pub pad_family: pyreal_input::pad::PadFamily,
    /// The screens before any world, while the host offers them.
    pub front_door: Option<crate::front_door::FrontDoorView>,
    /// What the player asked of them, for the host.
    pub front_door_requests: Vec<crate::front_door::FrontDoorRequest>,
    /// The world list's own state.
    pub worlds: worlds::Worlds,
    /// The waypoint's ring the world is asked to lay round the player this frame.
    pub waypoint_ring: Option<pyreal_client_contract::overlay::WaypointRing>,
    /// The waypoint's beacon the world is asked to stand at the waypoint this frame.
    pub waypoint_beacon: Option<pyreal_client_contract::overlay::WaypointBeacon>,
    /// When the player hid the interface with Hide Interface, while it is hidden.
    pub hidden: Option<f64>,
    /// How many frames the session's end has stood, and the server log-offs already said.
    disconnect_frames: u32,
    server_log_offs_said: u32,
}

/// The map's places as the plugins read them.
type PluginPlaces = Arc<[pyreal_client_contract::panels::map::MapPlace]>;

/// The map's places as the plugins read them (`nav.known_places`): the kinds the plugin
/// interface names, the rest left out.
fn plugin_places(
    places: &[panels::map::Place],
) -> Arc<[pyreal_client_contract::panels::map::MapPlace]> {
    use panels::map::PlaceKind as P;
    use pyreal_client_contract::panels::map::{MapPlace, MapPlaceKind as M};
    places
        .iter()
        .filter_map(|p| {
            let kind = match p.kind {
                P::Town => M::Town,
                P::Landmark => M::Landmark,
                P::Cottage => M::Cottage,
                P::Villa => M::Villa,
                P::Mansion => M::Mansion,
                P::Lifestone => M::Lifestone,
                P::Portal => M::Portal,
                P::Dungeon => M::Dungeon,
                P::Vendor => M::Vendor,
                P::Npc => M::Npc,
                _ => return None,
            };
            Some(MapPlace {
                kind,
                name: p.name.clone(),
                ns: p.ns,
                ew: p.ew,
            })
        })
        .collect()
}

impl HorizonUi {
    /// `/ra xp [level]`'s answer from the Experience Tracker's session; DreamWeave's levels go
    /// on past the game's table by its chart.
    fn xp_report(
        windows: &panels::Windows,
        now: f64,
        state: &game::GameState,
        asked: &str,
    ) -> String {
        let most = session_rates::XP_REPORT_MOST_LEVEL;
        let target = match asked.trim() {
            "" => None,
            t => match t.parse::<u32>() {
                Ok(n) if (2..=most).contains(&n) => Some(n),
                _ => {
                    return format!("Enter /ra xp followed by a level from 2 to {most}. Omit the level to use the next level.")
                }
            },
        };
        let Some(rates) = windows.session_rates(state, now) else {
            return "The Experience Tracker is unavailable on this server. No report is available."
                .to_owned();
        };
        let want = target.unwrap_or(state.level + 1);
        let chart = match state.server_facts().levels {
            Some(past) => past.extend(&state.level_totals, usize::try_from(want).unwrap_or(0)),
            None => state.level_totals.to_vec(),
        };
        session_rates::xp_report(&rates, state.level, state.total_xp, target, &chart)
    }

    /// The world's places as the map names them, for the plugins, once read.
    #[must_use]
    pub fn plugin_places(&self) -> Option<Arc<[pyreal_client_contract::panels::map::MapPlace]>> {
        self.plugin_places.as_ref().map(|(_, p)| Arc::clone(p))
    }

    /// The places the viewer comes across join their map, the notable ones told in chat; not in a
    /// dungeon or a portal's swirl, and an administrator, who sees every place, is told nothing.
    fn follow_discovery(&mut self, state: &game::GameState, who: &str, out: &mut Outcome) {
        // The plugins read the same places, wherever the character is.
        let places = self.windows.world_places(&self.art, state);
        self.windows.spell_lines.follow(
            &state.spell_places,
            &places,
            self.art.ac_data().as_deref(),
        );
        if self
            .plugin_places
            .as_ref()
            .is_none_or(|(from, _)| !Arc::ptr_eq(from, &places))
        {
            self.plugin_places = Some((Arc::clone(&places), plugin_places(&places)));
        }
        let world = state.explore.is_none().then_some(state.address.as_str());
        let discovery = &mut self.windows.discovery;
        discovery.load_for(self.hud.settings_dir.as_deref(), who, world);
        discovery.tick(self.time);
        let Some(here) = state
            .here
            .filter(|_| !who.is_empty() && !state.teleporting && !state.in_dungeon)
        else {
            return;
        };
        for place in self.windows.discovery.follow(&places, here) {
            // Announce Discovered Places off: the place joins the map unannounced.
            if state.is_admin || !self.options.announce_places || !discovery::announced(place.kind)
            {
                continue;
            }
            out.requests.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text: discovery::found_text(&place),
            });
        }
    }

    /// The waypoint kept for the character in the world, cleared once the player arrives, and the
    /// ring the world is to lay round them for it. Exploration Mode has none.
    fn follow_waypoint(&mut self, state: &game::GameState, out: &mut Outcome) {
        let who = match &state.explore {
            Some(e) => format!("explore|{}", explore::era_name(e.era)),
            None if state.in_world && !state.name.is_empty() => {
                format!("{}|{}", state.address, state.name)
            }
            None => String::new(),
        };
        self.windows.options_page.waypoint_style = self.options.waypoint_style;
        self.windows.options_page.waypoint_beacon = self.options.waypoint_beacon;
        self.windows.options_page.distance_units = self.options.distance_units;
        self.windows.options_page.nav_marks = self.options.nav_marks;
        self.windows.options_page.rynth_colours = self.options.rynth_colours;
        self.windows.options_page.land_view = self.options.land_view;
        self.windows.options_page.vision = self.options.vision;
        self.windows.dungeon.follow(
            state,
            &self.art,
            self.hud.settings_dir.as_deref(),
            &who,
            self.time,
        );
        self.windows
            .dungeon_window
            .load(self.hud.settings_dir.as_deref());
        self.windows
            .dungeon_atlas
            .load(self.hud.settings_dir.as_deref());
        self.follow_discovery(state, &who, out);
        self.windows.sense.load(self.hud.settings_dir.as_deref());
        for text in self.windows.sense.follow(state, self.time) {
            out.requests.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text,
            });
        }
        let waypoints = &mut self.windows.waypoints;
        if state.explore.is_some() {
            waypoints.explore();
        } else {
            waypoints.load_for(self.hud.settings_dir.as_deref(), &who);
        }
        // The corpse markers follow the character's deaths and corpses.
        if state.in_world && state.explore.is_none() {
            let deaths = &mut self.windows.death_recap;
            let seen = corpse::Seen::of(state, deaths.fresh(self.time, death_recap::LOSS_SECONDS));
            let news = waypoints.corpse.follow(&seen, self.time);
            deaths.follow_corpses(&news, &waypoints.corpse);
            let mut lines: Vec<_> = news.iter().filter_map(|(n, _)| n.line()).collect();
            lines.dedup();
            for line in lines {
                out.requests.push(UiRequest::DisplayChatText {
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                    channel: pyreal_client_model::chat::text_type::DEFAULT,
                    text: line.to_owned(),
                });
            }
        } else {
            waypoints.corpse.out_of_world();
        }
        self.waypoint_ring = None;
        self.waypoint_beacon = None;
        let Some(here) = state.here.filter(|_| !who.is_empty() && !state.teleporting) else {
            return;
        };
        if let Some(arrived) = waypoints.arrive(here) {
            out.requests.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text: format!("You have arrived at {}.", arrived.label()),
            });
            // A route's next step, from the journal, is the next waypoint.
            if let Some(next) =
                crate::ui::waypoint::next_route_page(&state.journal.pages, &arrived.label())
            {
                waypoints.set(crate::ui::waypoint::Waypoint {
                    ns: next.ns,
                    ew: next.ew,
                    name: Some(next.title.trim().to_owned()),
                });
                out.requests.push(UiRequest::DisplayChatText {
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                    channel: pyreal_client_model::chat::text_type::DEFAULT,
                    text: format!("Your waypoint is now {}.", next.title.trim()),
                });
            }
        }
        // The beacon stands at the waypoint itself, whatever step of a route is walked to.
        self.waypoint_beacon = waypoints
            .active
            .as_ref()
            .filter(|_| waypoint::outdoors(state))
            .and_then(|w| w.beacon(self.options.waypoint_beacon));
        // The ring points where the radar's arrow and the Navigation card's compass do.
        let Some((bearing, _)) =
            waypoint::target(self.hud.nav_card.as_ref(), state, waypoints.active.as_ref())
        else {
            return;
        };
        self.waypoint_ring = (!state.in_dungeon && self.options.waypoint_style.on_character())
            .then_some(pyreal_client_contract::overlay::WaypointRing {
                bearing,
                radius: waypoint::RING_RADIUS,
                camera_height: None,
            });
    }

    #[must_use]
    pub fn new(art: Arc<Art>, options: HorizonOptions) -> Self {
        let colours = options.colour_scheme.colours();
        let scheme = options.colour_scheme.scheme();
        let art = if art.scheme() == scheme.as_ref() {
            art
        } else {
            Arc::new(art.with_scheme(scheme))
        };
        let screen = match options.screen {
            StartScreen::Lobby => Screen::Lobby,
            StartScreen::Game => Screen::Game,
        };
        let mut windows = panels::Windows::default();
        windows.rynthsuite = options.rynthsuite;
        windows.rarity_colours = options.rarity_colours;
        windows.sets_shown = options.equipment_sets;
        windows.server_interfaces = options.server_interfaces;
        windows.server_window.switches = options.server_windows;
        windows.vendor_terms = options.vendor_terms;
        windows.monster_weaknesses = options.monster_weaknesses;
        windows.corpse_loot = options.corpse_loot;
        windows.learned_spell_opens = options.learned_spell_opens;
        for w in &options.open {
            windows.open_by_name(w);
        }
        let mut hud = hud::Hud::default();
        hud.log.tabs.clone_from(&options.chat);
        hud.log.rules.clone_from(&options.chat_rules);
        hud.log.left.clone_from(&options.chat_left);
        hud.combat_ammo = options.combat_ammo;
        hud.main_hand = options.dual_wield_main_hand;
        Self {
            art,
            left_seen: options.chat_left.clone(),
            chat_seen: options.chat.clone(),
            rules_seen: options.chat_rules.clone(),
            options,
            screen,
            colours,
            pregame: pregame::Pregame::default(),
            hud,
            windows,
            popouts_offered: false,
            panes: panels::popout::Panes::default(),
            low_power: low_power::CardMemory::default(),
            #[cfg(feature = "tablet")]
            touch: touch::Touch::default(),
            time: 0.0,
            asks_player: false,
            wants_escape: false,
            drops: Vec::new(),
            pointer_over_ui: false,
            plugin_places: None,
            drag_over_world: false,
            text_focus: false,
            preview_shown: false,
            in_world_since: None,
            said: 0,
            drag: None,
            host_buttons: Vec::new(),
            magic_notices: Vec::new(),
            airborne: false,
            pad_family: pyreal_input::pad::PadFamily::default(),
            front_door: None,
            front_door_requests: Vec::new(),
            worlds: worlds::Worlds::default(),
            waypoint_ring: None,
            waypoint_beacon: None,
            hidden: None,
            disconnect_frames: 0,
            server_log_offs_said: 0,
        }
    }

    /// The sample player, with its chat only on the first frame.
    fn preview_state(&mut self) -> game::GameState {
        let mut s = game::GameState::preview();
        if self.preview_shown {
            s.new_chat.clear();
        }
        self.preview_shown = true;
        s
    }

    /// The layout scale for a screen of `screen` pixels: the interface scale in effect on it
    /// ([`crate::scale::in_effect`]: the player's while the screen offers it, else the largest it
    /// offers up to 200%), a layout unit to a pixel at 100% on any screen of 1080 lines or more (a
    /// taller screen shows more, not larger); a shorter screen, which the layouts do not fit,
    /// shrinks them to fit its height.
    #[must_use]
    pub fn layout_scale(&self, screen: (f32, f32)) -> f32 {
        let fit = (screen.1 / 1080.0).clamp(0.5, 1.0);
        fit * crate::scale::in_effect(self.options.scale, screen)
    }

    /// Draw one frame of the interface into `list` and say what the player did.
    pub fn frame(
        &mut self,
        list: &mut DrawList,
        screen: (f32, f32),
        dt: f64,
        state: &game::GameState,
        input: &mut input::InputFrame,
    ) -> Outcome {
        self.time += dt;
        list.clear();
        // While Low-Power's card shows, the interface hidden under it has no input: the card's
        // button alone reads the pointer.
        let card_input = state.low_power_for.is_some().then(|| {
            std::mem::replace(
                input,
                input::InputFrame {
                    mouse: (-1.0e6, -1.0e6),
                    ..input::InputFrame::default()
                },
            )
        });
        crate::ui::waypoint::use_units(self.options.distance_units);
        // With no server to reach, a start on the game screen shows the HUD over a sample player.
        let preview;
        let world = state;
        let state = if self.options.screen == StartScreen::Game && state.host.is_empty() {
            preview = {
                // The sample player speaks where the game would let them.
                let mut s = self.preview_state();
                s.chat_focus = state.chat_focus.clone();
                s.host_question.clone_from(&state.host_question);
                s
            };
            &preview
        } else {
            state
        };

        let scale = self.layout_scale(screen);
        self.windows.canvas = crate::scale::touch().then_some((screen.0 / scale, screen.1 / scale));
        let art = Arc::clone(&self.art);
        let mut p = paint::Painter {
            list,
            art: &art,
            scale,
            screen,
            fade: 1.0,
        };
        let mut out = Outcome::default();
        // The world's own state, never the sample player's, and whether or not the chat is drawn.
        self.hud.log.look.clone_from(&self.options.chat_look);
        let page = &mut self.windows.options_page;
        page.chat_look.clone_from(&self.options.chat_look);
        self.hud.log.follow_world(world, self.time, &mut out);
        self.low_power.note_chat(&world.new_chat, world.wall);
        // The death recap keeps the hits taken, and opens the Journal at its Deaths tab on a death
        // unless the setting says not. The corpse marker reads what the death cost from it.
        if state.in_world && state.explore.is_none() {
            self.windows
                .load_deaths(self.hud.settings_dir.as_deref(), state);
        }
        if self.windows.death_recap.follow(state, self.time) {
            self.windows
                .death_came(self.options.death_recap_opens, self.time);
        }
        self.follow_waypoint(state, &mut out);
        self.windows
            .follow_dreamweave(state, self.hud.settings_dir.as_deref(), &mut out);
        self.windows.follow_server(state, self.time);
        self.hud
            .follow_activity(state, &mut self.windows, self.time, &mut out);
        self.windows.navigate.controls.clear();
        self.windows.navigate.texts.clear();
        self.windows
            .follow_navigate(p.art, state, self.time, &mut out);
        // RynthSuite's Global Inventory and Chat Translate stand down while RynthSuite is off.
        let suite = self.windows.rynthsuite;
        let ginv_open = self.windows.is_open(panels::WindowId::GlobalInventory);
        self.windows.global_inventory.follow(
            state,
            self.hud.settings_dir.as_deref(),
            self.time,
            ginv_open,
            suite,
        );
        self.windows.translate.follow(
            state,
            self.hud.settings_dir.as_deref(),
            &mut self.hud.log,
            self.time,
            suite,
            &mut out.requests,
        );
        if state.in_world {
            let dir = self.hud.settings_dir.as_deref();
            self.windows
                .marks
                .load_for(dir, &state.address, &state.name);
            self.windows
                .pack_filter
                .load_for(dir, &state.address, &state.name);
            self.windows
                .pack_names
                .load_for(dir, &state.address, &state.name);
            self.windows
                .spell_filters
                .load_for(dir, &state.address, &state.name);
            self.windows
                .salvage_multiple
                .load_for(dir, &state.address, &state.name);
            self.windows
                .salvage_multiple
                .follow(state, &mut out.requests);
            // Marks of items gone are dropped once the character's items have had time to come.
            let settled = self
                .in_world_since
                .is_some_and(|t| self.time - t >= panels::marks::SETTLE_SECONDS);
            self.windows
                .marks
                .follow(panels::marks::carried(state), settled);
            self.windows
                .title_dates
                .load_for(dir, &state.address, &state.name);
            self.windows
                .title_dates
                .follow(&state.titles.titles, state.wall);
            let paid = self.windows.follow_rates(state, self.time);
            self.windows.monsters_allowed = state.allows_feature(monsters::FEATURE);
            if self.windows.monsters_allowed {
                self.windows.monsters.places_off = !self.options.track_monster_places;
                self.windows
                    .monsters
                    .load_for(dir, &state.address, &state.name);
                self.windows.monsters.follow(state, self.time, &paid);
            } else {
                self.windows.monsters.left_world();
            }
            self.windows.exploration_shown = exploration::has_markers(state);
            if self.windows.exploration_shown {
                self.windows.exploration.load_for(dir, state);
                self.windows.exploration.follow(state);
            } else {
                self.windows.exploration.left_world();
            }
            self.windows
                .sort_rules
                .load_for(dir, &state.address, &state.name);
            self.windows
                .follow_automation(dir, &state.address, &state.name);
            self.windows
                .follow_equipment_sets(dir, &state.address, &state.name);
            self.windows
                .follow_command_buttons(dir, &state.address, &state.name);
            // Only where windows can be popped out: elsewhere the file is left as it is.
            if self.popouts_offered && self.options.allow_popouts {
                self.windows
                    .follow_popouts(dir, &state.address, &state.name, self.time);
            }
            // After the pop-outs, so a window popped out is theirs to open again.
            if self.options.remember_windows {
                self.windows
                    .follow_places(dir, &state.address, &state.name, self.time);
            }
            let server: Vec<_> = state
                .shortcuts
                .iter()
                .filter_map(|s| s.object.map(|o| (s.index, o)))
                .collect();
            self.windows.command_buttons.follow_shortcuts(&server);
            let dragging = self.drag.is_some() || self.panes.dragging();
            self.windows
                .follow_sort(state, self.time, settled, dragging, &mut out);
        } else {
            self.windows.marks.left_world();
            self.windows.salvage_multiple.left_world();
            self.windows.monsters.left_world();
            self.windows.exploration.left_world();
            self.windows.keep_places_now();
        }
        // The scripted steps: the first three seconds into the world, then one every two.
        if state.in_world && state.connected {
            let since = *self.in_world_since.get_or_insert(self.time);
            let due = self.said < self.options.script.len()
                && self.time - since
                    >= 3.0 + 2.0 * f64::from(u32::try_from(self.said).unwrap_or(0));
            if due {
                match &self.options.script[self.said] {
                    crate::options::ScriptStep::Say(line) => {
                        tracing::info!("saying {line:?}");
                        out.chat.push(line.clone());
                    }
                    crate::options::ScriptStep::Action(id) => out.actions.push(*id),
                    crate::options::ScriptStep::Select(name) => out.select.push(name.clone()),
                }
                self.said += 1;
            }
        } else {
            self.in_world_since = None;
        }
        // What is dragged from one window of the client's to another goes with the pointer.
        let ghost = self.panes.carry(input, &mut self.drag, screen);
        let mut ctx = kit::Ctx {
            kit: pyreal_ui_kit::widgets::Ctx {
                time: self.time,
                dt,
                input,
                colours: &self.colours,
                hot: false,
            },
            drag: &mut self.drag,
            drops: Vec::new(),
            magic: std::mem::take(&mut self.magic_notices),
            airborne: self.airborne,
            pad_family: self.pad_family,
        };
        // The selection glow breathes once a frame for every tile that shows it.
        self.windows.select_pulse = kit::select_pulse(self.time, false);
        // The plugin host's own windows (the plugin panel) and its dialog for a file take the
        // presses on them: nothing under them takes one first. While the dialog is up, Escape is
        // its own: it refuses it.
        let (mx, my) = ctx.input.mouse;
        // The reconnect box takes the presses and the keys: nothing under it takes one first.
        let reconnect = self.front_door.as_ref().and_then(|d| d.reconnect.clone());
        let held_for_reconnect = reconnect.is_some().then(|| {
            let i = &mut ctx.input;
            (
                std::mem::take(&mut i.pressed),
                std::mem::take(&mut i.released),
                std::mem::take(&mut i.keys),
                std::mem::take(&mut i.actions),
            )
        });
        let seat = &self.windows.plugins;
        let asked = state.host_question.is_some() && seat.host.asking.id().is_some();
        // A hidden interface's plugin windows take nothing; the host's question still does.
        let shown = self.hidden.is_none();
        let on_host = seat
            .host
            .rects(&seat.frame.views)
            .iter()
            .filter(|_| shown)
            .chain(asked.then_some(&seat.host.asking.drawn.frame))
            .any(|r| r.contains(mx, my));
        let held_for_host_window = on_host.then(|| std::mem::take(&mut ctx.input.pressed));
        let held_escape =
            state.host_question.is_some() && ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE);
        // What the HUD learned of the last character is not the next one's.
        if !state.in_world {
            self.hud.forget_character();
            self.windows.forget_character();
        }
        // Explore mode has a screen of its own, and its end goes back to the screens before it.
        if state.explore.is_some() {
            self.screen = Screen::Explore;
        } else if self.screen == Screen::Explore {
            self.screen = Screen::Worlds;
        }
        // The screen follows the game: the world is up once the player is in it.
        if state.in_world && self.screen != Screen::Game {
            self.screen = Screen::Game;
        }
        if !state.in_world && self.screen == Screen::Game && state.connected {
            self.screen = Screen::Lobby;
        }
        // With the screens before any world: the world list while no session is up, character
        // select once one is.
        if self.front_door.is_some() && !state.in_world && state.explore.is_none() {
            if !state.connected && !state.disconnected {
                self.screen = Screen::Worlds;
            } else if self.screen == Screen::Worlds {
                self.screen = Screen::Lobby;
            }
        }
        // Panels pop out in the world only, while the player allows it.
        self.windows.popouts_offered =
            self.popouts_offered && self.options.allow_popouts && self.screen == Screen::Game;
        self.windows.options_page.popouts_host = self.popouts_offered;
        // The map's world is built in the background from the log-on, so the map opens drawn.
        if matches!(
            self.screen,
            Screen::Entering | Screen::Game | Screen::Explore
        ) {
            self.windows.map_view.preload(&self.art);
        }
        // The interface hides in the world and explore mode only.
        if matches!(self.screen, Screen::Game | Screen::Explore) {
            hide::follow(&mut self.hidden, &mut ctx, state, self.time);
        } else {
            self.hidden = None;
        }
        if self.hidden.is_some() {
            *ctx.drag = None;
        }
        // One switch, on the Settings window and the Plugins screen alike, on every screen.
        self.windows.rynthsuite = self.options.rynthsuite;
        self.windows.options_page.rynthsuite = self.options.rynthsuite;
        self.worlds.rynthsuite = self.options.rynthsuite;
        match self.screen {
            Screen::Worlds => {
                let view = self.front_door.clone().unwrap_or_default();
                // The screen is under the Settings window: the pointer over it is not over them.
                let occluders = std::mem::replace(
                    &mut ctx.input.occluders,
                    self.windows
                        .covers(scale)
                        .into_iter()
                        .map(|(_, r)| r)
                        .collect(),
                );
                self.worlds.still = state.low_power_for.is_some();
                let asked = self.worlds.frame(
                    &mut p,
                    &mut ctx,
                    &view,
                    &mut self.front_door_requests,
                    &mut out,
                );
                ctx.input.occluders = occluders;
                if asked.settings {
                    self.windows.open(panels::WindowId::Options, self.time);
                }
                if asked.report_bug {
                    self.windows.open(panels::WindowId::BugReport, self.time);
                }
                if self.windows.is_open(panels::WindowId::Options)
                    || self.windows.is_open(panels::WindowId::BugReport)
                {
                    self.windows.options_page.scale = self.options.scale;
                    self.windows.options_page.cursor_size = self.options.cursor_size;
                    self.windows.options_page.window = screen;
                    self.windows.frame(&mut p, &mut ctx, state, &mut out);
                    self.windows
                        .options_questions(&mut p, &mut ctx, state, &mut out);
                }
            }
            Screen::Explore => {
                // The overlay and the corner's buttons are under the windows: the pointer over a
                // window is not over them.
                let occluders = std::mem::replace(
                    &mut ctx.input.occluders,
                    self.windows
                        .covers(scale)
                        .into_iter()
                        .map(|(_, r)| r)
                        .collect(),
                );
                // Escape closes an open window before it ends the mode.
                let escape =
                    self.windows.any_open() && ctx.input.take_key(pyreal_ui_kit::input::vk::ESCAPE);
                let blind = self
                    .hidden
                    .is_some()
                    .then(|| hide::Blind::begin(&p, &mut ctx));
                if let Some(view) = &state.explore {
                    let back = if self.front_door.is_some() {
                        "Back to the Worlds"
                    } else {
                        "Quit"
                    };
                    explore::frame(&mut p, &mut ctx, view, back, &mut out.explore);
                }
                let open = explore::Corner {
                    map: self.windows.is_open(panels::WindowId::Map),
                    settings: self.windows.is_open(panels::WindowId::Options),
                };
                let mut asked =
                    explore::corner(&mut p, &mut ctx, state.key_bindings.as_ref(), open);
                ctx.input.occluders = occluders;
                // The game's map and Settings keys open them too.
                for action in std::mem::take(&mut ctx.input.actions) {
                    match hud::window_for_action(action) {
                        Some(panels::WindowId::Map) => asked.map = true,
                        Some(panels::WindowId::Options) => asked.settings = true,
                        _ => {}
                    }
                }
                if escape {
                    ctx.input.keys.push(pyreal_ui_kit::input::vk::ESCAPE);
                }
                if asked.map {
                    self.windows.toggle(panels::WindowId::Map, self.time);
                }
                if asked.settings {
                    self.windows.toggle(panels::WindowId::Options, self.time);
                }
                let open = self.windows.any_open();
                if open {
                    self.windows.options_page.scale = self.options.scale;
                    self.windows.options_page.cursor_size = self.options.cursor_size;
                    self.windows.options_page.window = screen;
                    self.windows.frame(&mut p, &mut ctx, state, &mut out);
                }
                if let Some(b) = blind {
                    b.end(&mut p, &mut ctx);
                }
                if open {
                    self.windows
                        .options_questions(&mut p, &mut ctx, state, &mut out);
                }
            }
            Screen::Lobby | Screen::Entering | Screen::Creation => {
                // The plugin windows over the screen stand over its controls; their HUDs do not.
                let occluders = std::mem::replace(
                    &mut ctx.input.occluders,
                    self.windows.plugins.pregame_over().to_vec(),
                );
                let from = ctx.input.nav.targets.len();
                self.pregame.front_door = self.front_door.is_some();
                self.pregame.frame(
                    &mut self.screen,
                    &mut p,
                    &mut ctx,
                    state,
                    &self.options,
                    &mut out,
                );
                ctx.input.occluders = occluders;
                let game: Vec<crate::draw::Rect> = ctx.input.nav.targets
                    [from.min(ctx.input.nav.targets.len())..]
                    .iter()
                    .map(|t| t.rect)
                    .collect();
                self.windows.plugins.pregame(&mut p, &mut ctx, &game);
            }
            Screen::Game => {
                // A modal box takes this frame's presses, keys and typing before anything under
                // it: they are held back from the HUD and the windows until the box's turn.
                // While the key bindings page waits for a key, every key is the game's: the input
                // manager hands it to the page.
                if state
                    .key_bindings
                    .as_ref()
                    .and_then(|k| k.capture.as_ref())
                    .is_some_and(|c| c.question.is_none())
                {
                    ctx.input.keys.clear();
                    ctx.input.chars.clear();
                }
                self.hud.key_layout = self.options.key_layout_in_effect();
                // Any modal box still up from last frame, whoever asked it.
                let modal = self.hud.log_out_open()
                    || (state.in_world && self.options.asks_key_layout())
                    || state.prompts.iter().any(|p| p.modal)
                    || self.windows.options_modal(state)
                    || self.windows.questions_open()
                    || ctx.input.popups_last.iter().any(|p| p.modal);
                let held = modal.then(|| {
                    (
                        std::mem::take(&mut ctx.input.pressed),
                        std::mem::take(&mut ctx.input.keys),
                        std::mem::take(&mut ctx.input.chars),
                        std::mem::take(&mut ctx.input.wheel),
                    )
                });
                // The box answers Enter: the chat keys do not open the line under it.
                if modal {
                    ctx.input.actions.retain(|a| !chat::is_chat_action(*a));
                }
                // The game's boxes are drawn last, over everything: a press on one is the box's,
                // and nothing drawn under it may take it first.
                let (mx, my) = ctx.input.mouse;
                let on_a_box = !modal
                    && state.prompts.iter().enumerate().any(|(i, prompt)| {
                        pregame::dialog_rect(&p, &prompt.text, i).contains(mx, my)
                    });
                let held_press = on_a_box.then(|| std::mem::take(&mut ctx.input.pressed));
                // The low health warning's edges: over the world, under the HUD, kept while hidden.
                self.hud
                    .low_health
                    .frame(&mut p, state, self.options.low_health, dt);
                // A hidden interface runs blind, and what it draws is cut before the boxes.
                let blind = self
                    .hidden
                    .is_some()
                    .then(|| hide::Blind::begin(&p, &mut ctx));
                self.windows.note_number_typing(&ctx);
                self.hud.other_text_focus = self.windows.has_text_focus();
                let window_text = self.windows.text_focus_mark();
                // The plugins' windows open, closed and sized as the plugins have them; a press
                // off an open plugin choice's list closes it before anything under it sees it.
                self.windows.follow_plugins(&p, &ctx);
                self.windows.plugins.ui.begin(&p, &mut ctx.kit);
                // The tabs as the settings stand, when they changed, before the log is drawn: the
                // log keeps its own changes until the settings take them.
                if self.options.chat_left != self.left_seen {
                    self.hud.log.left.clone_from(&self.options.chat_left);
                    self.left_seen.clone_from(&self.options.chat_left);
                }
                if self.options.chat_rules != self.rules_seen {
                    self.hud.log.rules.clone_from(&self.options.chat_rules);
                    self.rules_seen.clone_from(&self.options.chat_rules);
                }
                if self.options.chat != self.chat_seen {
                    self.hud.log.tabs.clone_from(&self.options.chat);
                    self.chat_seen.clone_from(&self.options.chat);
                }
                // The HUD is under every window: the pointer over a window is not over it, but for
                // the parts kept always on top.
                self.hud.begin_on_top(&mut self.windows, &p, &ctx);
                ctx.input.surface = surface::hud("hud");
                ctx.input.occluders = self
                    .windows
                    .covers(scale)
                    .into_iter()
                    .map(|(_, r)| r)
                    .chain(self.windows.over_boxes())
                    .chain(self.hud.pad_menu_rect)
                    .collect();
                // The log window's popped-out tabs are over the HUD too.
                ctx.input.occluders.extend(self.hud.log.popped_rects());
                ctx.input.occluders.extend(self.hud.log.menu_rect());
                ctx.input.occluders.extend(self.hud.log.suggested_rect());
                ctx.input.occluders.extend(self.hud.layout.top.cover());
                // An open plugin choice's list is over it too. A plugin's locked HUD is not: the HUD's
                // own elements and controls take the pointer under one.
                ctx.input
                    .occluders
                    .extend(self.windows.plugins.ui.choice_rect(&p));
                // Unlocked, the plugins' HUDs as last drawn are over the HUD's own elements too: a
                // press there takes hold of one to move it.
                ctx.input
                    .occluders
                    .extend(self.windows.plugins.unlocked_at.iter().copied());
                // The plugins' labels in the world and Sense's marks, under the whole HUD.
                self.windows.plugins.labels(&mut p);
                self.hud
                    .sense_marks(&mut p, &ctx, state, &self.windows.sense);
                self.hud.plugin_radar = self.windows.plugins.frame.marks.radar.clone();
                self.hud.screen_middle = p.screen.0 / 2.0;
                let hud_from = ctx.input.nav.targets.len();
                self.hud
                    .pad_world(&mut ctx, state, &mut self.windows, &mut out);
                self.hud
                    .game_keys(&mut ctx, state, &mut self.windows, &mut out);
                #[cfg(feature = "tablet")]
                self.touch
                    .frame(&mut p, state, &mut self.windows, self.time, &mut out);
                #[cfg(feature = "tablet")]
                if self.touch.on {
                    self.touch.wheels.load_for(
                        self.hud.settings_dir.as_deref(),
                        &state.address,
                        &state.name,
                    );
                    self.hud.bars_away = !self.touch.wheels.hotbar;
                    self.hud.route_card_away = true;
                    self.hud.log.under_moon = !self.touch.wheels.bar_away;
                }
                self.hud
                    .frame(&mut p, &mut ctx, state, &mut self.windows, &mut out);
                self.hud.alt_ring(&mut p, &ctx, state);
                // The plugins' HUDs, bar and arrow: over the HUD's own elements and under every
                // window.
                let hud_occluders = std::mem::take(&mut ctx.input.occluders);
                ctx.input.occluders = self
                    .windows
                    .covers(scale)
                    .into_iter()
                    .map(|(_, r)| r)
                    .chain(self.windows.over_boxes())
                    .chain(self.hud.pad_menu_rect)
                    .chain(self.windows.plugins.ui.choice_rect(&p))
                    .chain(self.hud.layout.top.cover().iter().copied())
                    .collect();
                let editing = self.windows.is_open(panels::WindowId::Layout);
                // The HUD's own elements as drawn this frame, and its controls.
                let game: Vec<crate::draw::Rect> = self
                    .hud
                    .layout
                    .outlines
                    .iter()
                    .filter(|(name, _)| !crate::ui::layout::is_plugin_hud(name))
                    .map(|(_, r)| *r)
                    .chain(
                        ctx.input.nav.targets[hud_from.min(ctx.input.nav.targets.len())..]
                            .iter()
                            .map(|t| t.rect),
                    )
                    .collect();
                self.windows
                    .plugins
                    .huds(&mut p, &mut ctx, &mut self.hud.layout, editing, &game);
                ctx.input.occluders = hud_occluders;
                self.windows.spell_tab = self.hud.spell_tab();
                self.windows.options_page.scale = self.options.scale;
                self.windows.options_page.cursor_size = self.options.cursor_size;
                self.windows.options_page.window = screen;
                self.windows.options_page.orbit = self.options.orbit;
                self.windows.options_page.pad = self.options.pad;
                self.windows.options_page.minimap_rotates = self.options.minimap_rotates;
                self.hud.minimap_rotates = self.options.minimap_rotates;
                self.windows.assess_on_hover = self.options.assess_on_hover;
                self.windows.assess_looted = self.options.assess_looted;
                self.windows.xp_tracker.on = self.options.experience_tracker;
                self.windows.xp_tracker.hidden = crate::ui::panels::xp_tracker::hidden_rows(
                    &self.options.experience_tracker_hidden,
                );
                self.windows.options_page.experience_tracker = self.options.experience_tracker;
                self.windows.quest_notices_all = self.options.quest_notices_all;
                self.windows.tracker.notify_all = self.options.quest_notices_all;
                self.windows.options_page.assess_on_hover = self.options.assess_on_hover;
                self.windows.options_page.assess_looted = self.options.assess_looted;
                self.windows.options_page.character_backup = self.options.character_backup;
                self.windows.options_page.reconnect = self.options.reconnect;
                self.windows.options_page.preview_updates = self.options.preview_updates;
                self.windows.compare_worn = self.options.compare_worn;
                self.hud.keep_spells_lit = !self.options.spell_dimming;
                self.windows.options_page.spell_dimming = self.options.spell_dimming;
                self.hud.combat_ammo = self.options.combat_ammo;
                self.hud.main_hand = self.options.dual_wield_main_hand;
                self.windows.options_page.combat_ammo = self.options.combat_ammo;
                self.hud.bars_locked = self.options.bars_locked;
                self.windows.options_page.bars_locked = self.options.bars_locked;
                self.windows.options_page.compare_worn = self.options.compare_worn;
                self.windows.skill_formulas = self.options.skill_formulas;
                self.windows.options_page.skill_formulas = self.options.skill_formulas;
                self.windows.rarity_colours = self.options.rarity_colours;
                self.windows.options_page.rarity_colours = self.options.rarity_colours;
                self.windows.sets_shown = self.options.equipment_sets;
                self.windows.options_page.equipment_sets = self.options.equipment_sets;
                self.windows.server_interfaces = self.options.server_interfaces;
                self.windows.options_page.server_interfaces = self.options.server_interfaces;
                self.windows.server_window.switches = self.options.server_windows;
                self.windows.options_page.server_windows = self.options.server_windows;
                self.windows.vendor_terms = self.options.vendor_terms;
                self.windows.options_page.vendor_terms = self.options.vendor_terms;
                self.windows.monster_weaknesses = self.options.monster_weaknesses;
                self.windows.options_page.monster_weaknesses = self.options.monster_weaknesses;
                self.windows.corpse_loot = self.options.corpse_loot;
                self.windows.options_page.corpse_loot = self.options.corpse_loot;
                self.windows.learned_spell_opens = self.options.learned_spell_opens;
                self.windows.options_page.learned_spell_opens = self.options.learned_spell_opens;
                self.windows.options_page.announce_places = self.options.announce_places;
                self.windows.show_item_counts = self.options.item_counts;
                self.windows.rynthsort_bags = self.options.rynthsort_bags;
                self.windows.options_page.rynthsort_bags = self.options.rynthsort_bags;
                self.windows.sort_loot = self.options.sort_loot;
                self.windows.options_page.sort_loot = self.options.sort_loot;
                self.windows.options_page.item_counts = self.options.item_counts;
                self.windows.options_page.effects_ending = self.options.effects_ending;
                self.hud.ending.threshold = self.options.effects_ending;
                self.windows.options_page.low_health = self.options.low_health;
                self.windows.options_page.death_recap_opens = self.options.death_recap_opens;
                self.hud.spell_rows = self.options.spell_rows;
                self.hud.action_rows = self.options.action_rows;
                self.hud.status_style = self.options.status_style;
                self.hud.party_size = self.options.party_size;
                self.hud.combat_numbers.switches = self.options.combat_numbers;
                self.windows.options_page.combat_numbers = self.options.combat_numbers;
                self.windows.options_page.status_style = self.options.status_style;
                self.windows.options_page.party_size = self.options.party_size;
                self.windows.options_page.colour_scheme = self.options.colour_scheme;
                self.windows.options_page.allow_popouts = self.options.allow_popouts;
                self.windows.options_page.remember_windows = self.options.remember_windows;
                self.windows.options_page.waypoint_style = self.options.waypoint_style;
                self.windows.options_page.waypoint_beacon = self.options.waypoint_beacon;
                self.windows.options_page.distance_units = self.options.distance_units;
                self.windows.options_page.nav_marks = self.options.nav_marks;
                self.windows.options_page.rynth_colours = self.options.rynth_colours;
                self.windows.options_page.land_view = self.options.land_view;
                self.windows.options_page.vision = self.options.vision;
                self.hud.combat_numbers.gains =
                    crate::ui::gains::Gains::of(&self.options.vision, self.options.rynthsuite);
                self.hud.waypoint_style = self.options.waypoint_style;
                self.hud.awareness = self.options.awareness;
                // Under Show DreamWeave Interface, as the quest markers are.
                self.hud.awareness.all_debuffs &= self.options.server_interfaces;
                self.hud.awareness.nearby_health &= self
                    .options
                    .server_windows
                    .shows(Some(crate::ui::panels::servers::leaftide::ID));
                self.windows.options_page.awareness = self.options.awareness;
                self.windows.dungeon.spoilers = self.options.awareness.spoilers;
                self.windows.options_page.chat = self.hud.log.tabs.clone();
                self.windows
                    .options_page
                    .chat_rules
                    .clone_from(&self.hud.log.rules);
                self.windows
                    .options_page
                    .chat_rule_counts
                    .clone_from(&self.hud.log.rule_counts);
                self.windows.options_page.chat_style = self.options.chat_style;
                self.windows.options_page.key_layout = self.options.key_layout_in_effect();
                self.windows.options_page.inverted_camera_keys = self.options.inverted_camera_keys;
                self.hud.log.style = self.options.chat_style;
                self.hud.log.server_commands = if self.windows.server_window.offered {
                    self.windows.server_window.commands.clone()
                } else {
                    self.windows.dreamweave.commands.clone()
                };
                self.windows
                    .options_page
                    .chat_look
                    .clone_from(&self.options.chat_look);
                self.hud.log.editing = self.windows.is_open(panels::WindowId::Layout);
                // The log window's popped-out tabs and its menus are over the HUD and under every
                // window: the pointer over a window is not over them.
                ctx.input.surface = surface::OVERLAYS;
                ctx.input.occluders = self
                    .windows
                    .covers(scale)
                    .into_iter()
                    .map(|(_, r)| r)
                    .chain(self.windows.over_boxes())
                    .chain(self.hud.pad_menu_rect)
                    .chain(self.hud.layout.top.cover().iter().copied())
                    .collect();
                // The HUD Layout window and the outlines it moves are over them too.
                let layout = self.hud.layout_rects(&self.windows, scale, p.screen);
                let windows_only = ctx.input.occluders.len();
                ctx.input.occluders.extend(layout);
                let layout = &mut self.hud.layout;
                self.hud
                    .log
                    .overlays(&mut p, &mut ctx, state, layout, &mut out);
                // A tab menu's Rules opens Settings on the Chat page's rules.
                if std::mem::take(&mut out.open_chat_rules) {
                    self.windows.open(panels::WindowId::Options, self.time);
                    let page = &mut self.windows.options_page;
                    page.tab = panels::options::tab::CHAT;
                    page.chat_tab = None;
                    page.chat_rules_open = true;
                }
                ctx.input.occluders.truncate(windows_only);
                self.hud.cover_drops(&mut ctx);
                self.hud.layout_overlay(&mut p, &mut ctx, &mut self.windows);
                self.hud.tell_rows(&mut out);
                self.windows.party_bars = !self.hud.retail_hidden.contains("party");
                self.windows
                    .frame_windows(&mut p, &mut ctx, state, &mut out);
                self.hud.lay_on_top(&mut self.windows, &mut p, &mut ctx);
                // The warnings over every window, under the menus and tooltips over them.
                ctx.input.surface = surface::OVER_WINDOWS;
                self.hud.warnings(&mut p, &ctx, &self.windows);
                self.windows.frame_over(&mut p, &mut ctx, state, &mut out);
                // An open plugin choice's list and a plugin control's tooltip, over every window.
                ctx.input.occluders.clear();
                self.windows.plugins.ui.top(&mut p, &mut ctx.kit);
                self.hud.pad_menu(&mut p, &mut ctx, &mut self.windows);
                // The popped-out panels, each on its own window; what they ask joins what the
                // game window's did.
                if let Some(ghost) = &ghost {
                    ghost.draw_on_game(&mut p);
                }
                panels::popout::draw(
                    &mut self.panes,
                    &mut self.windows,
                    &p,
                    &panels::popout::Frame {
                        time: self.time,
                        dt,
                        art: &art,
                        colours: &self.colours,
                        airborne: self.airborne,
                        pad_family: self.pad_family,
                        held: modal,
                        modifiers: (ctx.input.shift, ctx.input.ctrl, ctx.input.alt),
                        ghost: ghost.as_ref(),
                    },
                    state,
                    &mut out,
                );
                for ask in std::mem::take(&mut self.windows.rynth_settings.hud_asks) {
                    self.hud.rynth_ask(ask, &mut self.windows);
                }
                if let Some(text) = out.chat_prefill.take() {
                    self.hud.open_chat(text);
                }
                let paste = out.chat_paste.take();
                if let Some(text) = paste.or_else(|| self.windows.server_window.paste()) {
                    self.hud.log.paste(&text, &state.chat_draft);
                }
                if let Some(line) = out.chat_item.take() {
                    self.hud.log.paste_item(line, &state.chat_draft);
                }
                if let Some((ns, ew)) = out.waypoint_to.take() {
                    let answer = self.windows.waypoints.command(
                        pyreal_client_model::cmd::waypoint::WaypointCommand::Set {
                            ns,
                            ew,
                            name: None,
                        },
                    );
                    out.requests.push(UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_client_model::chat::text_type::DEFAULT,
                        text: answer,
                    });
                }
                self.hud
                    .details_shown(self.windows.item_details().first().map(|d| d.id));
                self.hud.frame_overlays(&mut p, &mut ctx, state, &mut out);
                if let Some(b) = blind {
                    b.end(&mut p, &mut ctx);
                    self.windows.doll = None;
                }
                if let Some((pressed, keys, chars, wheel)) = held {
                    ctx.input.pressed = pressed;
                    ctx.input.keys = keys;
                    ctx.input.chars = chars;
                    ctx.input.wheel = wheel;
                }
                if let Some(pressed) = held_press {
                    ctx.input.pressed = pressed;
                }
                prompts(&mut p, &mut ctx, state, &mut out);
                if let Some(words) = self.hud.log.find_asked.take() {
                    self.windows.find_feature.set_query(&words);
                    self.windows.open(panels::WindowId::FindFeature, self.time);
                }
                if let Some(words) = self.hud.log.ginv_asked.take() {
                    if let Some(said) = self
                        .windows
                        .global_inventory_asked(&words, state, self.time)
                    {
                        out.requests.push(said);
                    }
                }
                if let Some(words) = self.hud.log.translate_asked.take() {
                    let (said, window) = self.windows.translate.command(&words);
                    if window {
                        self.windows.toggle(panels::WindowId::Translate, self.time);
                    }
                    for text in said {
                        out.requests.push(UiRequest::DisplayChatText {
                            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                            channel: pyreal_client_model::chat::text_type::DEFAULT,
                            text,
                        });
                    }
                }
                if let Some(asked) = self.hud.log.xp_asked.take() {
                    let text = Self::xp_report(&self.windows, self.time, state, &asked);
                    out.requests.push(UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_client_model::chat::text_type::DEFAULT,
                        text,
                    });
                }
                if std::mem::take(&mut self.hud.log.why_asked) {
                    out.requests.push(self.windows.automation_why());
                }
                for (word, rest) in std::mem::take(&mut self.hud.log.windows_asked) {
                    if let Some(text) =
                        self.windows
                            .ra_window_word((word, &rest), state, self.time, &mut out)
                    {
                        out.requests.push(UiRequest::DisplayChatText {
                            feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                            channel: pyreal_client_model::chat::text_type::DEFAULT,
                            text,
                        });
                    }
                }
                if let Some(asked) = self.hud.log.mob_asked.take() {
                    let name = if asked.is_empty() {
                        state
                            .target
                            .as_ref()
                            .map(|t| t.name.clone())
                            .unwrap_or_default()
                    } else {
                        asked
                    };
                    let text = if name.is_empty() {
                        "Name a monster, or select one: /ra mobwhere followed by its name."
                            .to_owned()
                    } else if !self.windows.monsters_allowed {
                        "The server disables Spawns in the Journal, so spawn locations are not recorded."
                            .to_owned()
                    } else {
                        self.windows.monsters.where_seen(&name)
                    };
                    out.requests.push(UiRequest::DisplayChatText {
                        feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                        channel: pyreal_client_model::chat::text_type::DEFAULT,
                        text,
                    });
                }
                self.hud.log_out_question(&mut p, &mut ctx, &mut out);
                if state.in_world && self.options.asks_key_layout() {
                    self.hud.key_layout_question(&mut p, &mut ctx, &mut out);
                }
                self.windows
                    .options_questions(&mut p, &mut ctx, state, &mut out);
                self.windows.questions(&mut p, &mut ctx, state, &mut out);
                if std::mem::take(&mut self.windows.options_page.layout_reset) {
                    self.hud.reset_layout(&mut self.windows);
                    self.hud.tell_rows(&mut out);
                }
                self.windows.keep_question(&mut p, &mut ctx);
                self.windows.button_question(&mut p, &mut ctx, &mut out);
                self.windows.group_question(&mut p, &mut ctx, &mut out);
                // A window's box not drawn with the keyboard this frame lets it go; one in a
                // popped-out window is drawn there.
                let drawn =
                    ctx.input.text_focus || self.hud.log.has_text_focus() || self.panes.typing();
                self.windows.let_go_undrawn_text(window_text, drawn);
                let part = self.windows.part_of_stack();
                // A picked item of a group carries the whole group.
                let group = ctx
                    .drag
                    .as_ref()
                    .filter(|d| self.windows.in_group(d.item))
                    .map(|_| self.windows.picked_items(state))
                    .unwrap_or_default();
                drag_step(
                    &mut p,
                    &mut ctx,
                    (&self.hud.drop_slots, &self.hud.named),
                    self.hud.layout.top.owner(),
                    part,
                    &group,
                    &mut out,
                );
                // A drag of a picked item onto a pack moves the whole group.
                self.windows.group_requests(state, &mut out.requests);
                // What would sell, salvage, trade, give or drop a Keep item or a piece of an
                // equipment set waits for a yes.
                out.drops_at = self
                    .windows
                    .hold_keep(state, ctx.input.mouse, &mut out.requests);
                if let Some((slot, bind)) = out.cross_bind.take() {
                    self.hud.cross.assign(slot, Some(bind));
                }
                if let Some(line) = out.button_ask.take() {
                    self.windows.button_asked = Some(line);
                }
                if let Some((id, from, to)) = out.button_place.take() {
                    self.windows
                        .place_command_button(state, id, from, to, &mut out.requests);
                }
                // A command button kept off the bar while RynthSuite is off stays where it was, and
                // so does a set while Equipment Sets is off. A shown set there moves or leaves the
                // same way, whether RynthSuite is on or not.
                if let Some((to, from)) = out.item_on_bar.take().filter(|(to, _)| {
                    let w = &self.windows;
                    let hidden_set = !w.sets_shown && w.command_buttons.set_on_bar(*to).is_some();
                    (w.rynthsuite && !hidden_set) || w.bar_set(*to).is_some()
                }) {
                    self.windows.command_buttons.item_dropped_on_bar(to, from);
                }
                if let Some((spell, from, to)) = out.spell_place.take() {
                    let placed = self.hud.place_spell(state, spell, from, to);
                    out.requests.extend(placed);
                }
                if let Some(bind) = out.bind_to_hotbar.take() {
                    self.hud.cross.binding = Some(bind);
                }
                // A slot's plugin command goes to the plugin as the player's own.
                for (plugin, verb) in std::mem::take(&mut out.plugin_commands) {
                    self.windows
                        .plugins
                        .push_input(pyreal_plugin_ui::Input::Command { plugin, verb });
                }
            }
        }
        // Windows are popped out in the world only.
        if self.screen != Screen::Game {
            self.panes.by_id.clear();
        }
        if let Some(since) = self.hidden {
            hide::draw_notice(&mut p, state.key_bindings.as_ref(), since, self.time);
        }
        if let Some(r) = reconnect {
            use crate::front_door::ReconnectAsk;
            self.disconnect_frames = 0;
            if let Some((pressed, released, keys, actions)) = held_for_reconnect {
                let i = &mut ctx.input;
                (i.pressed, i.released, i.keys, i.actions) = (pressed, released, keys, actions);
            }
            let asks: &[(&str, ReconnectAsk)] = if !r.trying {
                &[("OK", ReconnectAsk::Close)]
            } else if r.try_now {
                &[
                    ("Try Now", ReconnectAsk::TryNow),
                    ("Cancel", ReconnectAsk::Cancel),
                ]
            } else {
                &[("Cancel", ReconnectAsk::Cancel)]
            };
            let words: Vec<&str> = asks.iter().map(|(w, _)| *w).collect();
            if let Some(i) = pregame::message_box(&mut p, &mut ctx, &r.title, &r.text, &words) {
                self.front_door_requests
                    .push(crate::front_door::FrontDoorRequest::Reconnect(asks[i].1));
            }
        } else if state.disconnected {
            // The screens before any world have a frame to say whether they try again.
            self.disconnect_frames = self.disconnect_frames.saturating_add(1);
            if self.front_door.is_none() || self.disconnect_frames > 1 {
                let mut text = state
                    .failure
                    .clone()
                    .unwrap_or_else(|| "The connection to the server was lost.".to_owned());
                if let Some(line) = state.failure_line.as_deref() {
                    text.push_str("\n\n");
                    text.push_str(&pyreal_client_contract::disconnect::last_line_words(line));
                }
                // With the screens before any world, back to the world list; else the run ends.
                let way = if self.front_door.is_some() {
                    "OK"
                } else {
                    "Exit"
                };
                if pregame::message_box(&mut p, &mut ctx, "Unable to Continue", &text, &[way])
                    .is_some()
                {
                    if self.front_door.is_some() {
                        self.front_door_requests
                            .push(crate::front_door::FrontDoorRequest::LogOut);
                    } else {
                        out.quit = true;
                    }
                }
            }
        } else {
            self.disconnect_frames = 0;
            // The server logged the character off unasked: character select says so once.
            if state.server_log_offs != self.server_log_offs_said && self.screen != Screen::Game {
                let mut text = pyreal_client_contract::disconnect::SERVER_LOGGED_OFF.to_owned();
                if let Some(line) = state.server_log_off_line.as_deref() {
                    text.push_str("\n\n");
                    text.push_str(&pyreal_client_contract::disconnect::last_line_words(line));
                }
                if pregame::message_box(&mut p, &mut ctx, "Logged Off", &text, &["OK"]).is_some() {
                    self.server_log_offs_said = state.server_log_offs;
                }
            }
        }
        // The plugin host's own tier over everything: its windows, then its question.
        ctx.input.occluders.clear();
        ctx.input.surface = surface::HOST;
        if let Some(pressed) = held_for_host_window {
            ctx.input.pressed = pressed;
        }
        if held_escape {
            ctx.input.keys.push(pyreal_ui_kit::input::vk::ESCAPE);
        }
        let seat = &mut self.windows.plugins;
        let blind = self
            .hidden
            .is_some()
            .then(|| hide::Blind::begin(&p, &mut ctx));
        seat.host.windows(&mut p, &mut ctx.kit, &seat.frame.views);
        if let Some(b) = blind {
            b.end(&mut p, &mut ctx);
        }
        seat.host
            .ask(&mut p, &mut ctx.kit, state.host_question.as_ref());
        self.host_buttons = if state.host_question.is_some() {
            seat.host.asking.drawn.buttons.clone()
        } else {
            Vec::new()
        };
        if let Some(reply) = seat.host.take_reply() {
            out.host_reply = Some(reply);
        }
        kit::asked_tooltip(&mut p, &mut ctx);
        hud::pad::overlays(&mut p, &mut ctx);
        self.drops = std::mem::take(&mut ctx.drops);
        self.asks_player = !state.prompts.is_empty()
            || state.host_question.is_some()
            || self.hud.log_out_open()
            || (state.in_world && self.options.asks_key_layout())
            || self.windows.options_modal(state)
            || self.windows.questions_open()
            || (self.windows.is_open(panels::WindowId::Lua) && self.windows.lua.asking());
        self.windows.script_strips(&art, &mut ctx, screen);
        self.pointer_over_ui = ctx.hot || ctx.input.captured;
        self.drag_over_world = !ctx.hot
            && !ghost
                .as_ref()
                .is_some_and(panels::popout::Ghost::over_popped_out)
            && ctx.drag.as_ref().is_some_and(Drag::lands_in_world);
        #[cfg(feature = "tablet")]
        if self.touch.on && self.screen == Screen::Game {
            let finger = self.touch.finger.take();
            self.touch.wheels.frame(
                &mut p,
                state,
                &mut self.windows,
                self.hud.settings_dir.as_deref(),
                finger,
                self.time,
                &mut out,
            );
        }
        self.text_focus = ctx.input.text_focus;
        #[cfg(feature = "tablet")]
        if self.text_focus {
            if let Some((before, after)) = ctx.input.edit.shown() {
                touch::typing(&mut p, &before, &after);
            }
        }
        // Escape is the interface's while it has something to close or let go of; otherwise it is
        // the game's (cancel a use, let a power bar go).
        self.wants_escape = self.screen != Screen::Game
            || self.hidden.is_some()
            || self.text_focus
            || self.drag.is_some()
            || state.prompts.iter().any(|p| p.modal)
            || state.host_question.is_some()
            || self.hud.wants_escape()
            || self.windows.any_open()
            || self.windows.admin.map_armed
            || (self.screen == Screen::Game
                && (hud::escape_deselects(state, false) || hud::escape_logs_out(state, false)));
        // The hotkeys fired since the last frame are carried out, and `/rc hotkey` answered.
        self.windows.follow_hotkeys(state, self.time, &mut out);
        // Low-Power Mode draws its card alone, in place of the world and the interface.
        self.low_power.showing = card_input.is_some();
        if let Some(real) = card_input {
            // The previews placed in the list it clears go with it, or they draw over the card.
            self.windows.doll = None;
            self.pregame.doll = None;
            if let Some(c) = self.pregame.creation.as_mut() {
                c.preview = None;
            }
            // The card takes every press, and its button reads the pointer clear of the popups
            // and windows the interface had before.
            let mut card = input::InputFrame {
                mouse: real.mouse,
                down: real.down,
                pressed: real.pressed,
                released: real.released,
                ..input::InputFrame::default()
            };
            let rates = self.windows.session_rates(world, self.time);
            out.leave_low_power = low_power::draw_card(
                p.list,
                &art,
                &self.colours,
                scale,
                screen,
                world,
                &self.windows.automation.view,
                rates.as_ref(),
                &mut self.low_power,
                &mut card,
            );
            *input = real;
            self.pointer_over_ui = true;
        }
        out
    }
}

/// The game's boxes: its messages, one OK each, and its question on screen, Yes or No, with how
/// many more wait behind it.
fn prompts(
    p: &mut paint::Painter<'_>,
    ctx: &mut kit::Ctx<'_>,
    state: &game::GameState,
    out: &mut Outcome,
) {
    // The pad's A says yes to the question on top.
    if std::mem::take(&mut ctx.input.pad.confirm) {
        if let Some(prompt) = state.prompts.last() {
            out.answers.push((prompt.id, true));
        }
    }
    for (i, prompt) in state.prompts.iter().enumerate() {
        let (title, buttons): (&str, &[&str]) = if let Some(offer) = &prompt.offer {
            (offer, &["Accept", "Decline"])
        } else if prompt.question {
            ("Confirm", &["Yes", "No"])
        } else {
            ("Notice", &["OK"])
        };
        let title = if prompt.waiting > 0 {
            format!("{title} ({} more waiting)", prompt.waiting)
        } else {
            title.to_owned()
        };
        if let Some(b) = pregame::dialog_box(p, ctx, &title, &prompt.text, buttons, prompt.modal, i)
        {
            out.answers.push((prompt.id, b == 0));
        }
    }
}

/// The game's actions the interface answers itself, rather than the game: the shortcut keys and
/// the make-shortcut key, the windows' keys, Hide Interface, and logging out and quitting.
#[must_use]
pub fn takes_action(action: u32) -> bool {
    pyreal_ui_logic::shortcuts::shortcut_action(action).is_some()
        || hud::spell_row_slot(action).is_some()
        || hud::window_for_action(action).is_some()
        || chat::is_chat_action(action)
        || action == hud::ACTION_LOG_OUT
        || action == hud::ACTION_QUIT
        || action == hud::ACTION_USE
        || action == hud::ACTION_SPLIT
        || action == hud::ACTION_GIVE
        || action == hud::ACTION_DROP
        || panels::item_keys::is_item_key(action)
        || action == hud::ACTION_NEXT_MONSTER
        || action == hud::ACTION_PREVIOUS_MONSTER
        || action == pyreal_client_contract::actions::pyreal::HIDE_INTERFACE.0
        || action == pyreal_client_contract::actions::pyreal::LOOT_ALL.0
        || action == pyreal_client_contract::actions::pyreal::MARK_KEEP.0
        || action == pyreal_client_contract::actions::pyreal::MARK_JUNK.0
        || action == pyreal_client_contract::actions::pyreal::TIDY_PACK.0
        || action == pyreal_client_contract::actions::pyreal::STOP_ALL_AUTOMATION.0
        || action == pyreal_client_contract::actions::pyreal::AUTOMATION_PANIC.0
}

/// The requests that put `spell_id` at `index` on a tab holding `rows`. A spell the tab already
/// holds moves there instead of appearing twice; a slot after its old place is one earlier once
/// it has left.
pub(crate) fn place_spell(rows: &[u32], spell_id: u32, index: usize, tab: usize) -> Vec<UiRequest> {
    let index = i32::try_from(index).unwrap_or(i32::MAX);
    pyreal_client_contract::spellbook::FavoritePlan::new(rows, rows, spell_id, index, true)
        .map_or_else(Vec::new, |plan| plan.requests(spell_id, tab))
}

/// The ground of the badge that counts a carried group.
pub const GROUP_BADGE: u32 = 0xD018_1008;

/// How strongly a carried thing shows, so what lies under it shows through.
pub const CARRIED_ALPHA: f32 = 0.65;

/// A thing carried, drawn at `(x, y)`: its own picture alone, with no slot under it, lifted a
/// little off where it is held, faint enough to see through.
pub(crate) fn draw_lifted(
    p: &mut paint::Painter<'_>,
    icon: &crate::art::Sprite,
    (x, y): (f32, f32),
) {
    p.sprite(
        icon,
        lifted_rect(p.scale, (x, y)),
        crate::draw::with_alpha(crate::draw::WHITE, CARRIED_ALPHA),
    );
}

/// Where a thing carried at `(x, y)` is drawn.
fn lifted_rect(k: f32, (x, y): (f32, f32)) -> crate::draw::Rect {
    let s = 40.0 * k;
    crate::draw::Rect::new(x - s / 2.0 - 4.0 * k, y - s / 2.0 - 6.0 * k, s, s)
}

/// A group carried at `(x, y)`: up to two of the others' pictures fanned behind the one held,
/// each fainter, and how many there are in a badge at its corner.
fn draw_group_lifted(
    p: &mut paint::Painter<'_>,
    held: Option<&crate::art::Sprite>,
    behind: &[crate::art::Sprite],
    count: usize,
    (x, y): (f32, f32),
) {
    let k = p.scale;
    let r = lifted_rect(k, (x, y));
    for (i, s) in behind.iter().enumerate().take(2).rev() {
        #[allow(clippy::cast_precision_loss)]
        let step = (i + 1) as f32 * 6.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let alpha = CARRIED_ALPHA * (0.85 - 0.25 * i as f32);
        let at = crate::draw::Rect::new(r.x + step, r.y - step, r.w, r.h);
        p.sprite(s, at, crate::draw::with_alpha(crate::draw::WHITE, alpha));
    }
    if let Some(held) = held {
        draw_lifted(p, held, (x, y));
    }
    let style = paint::TextStyle::new(crate::art::Family::Numerals, 11.0, kit::SELECT_CORE)
        .edge(0xFF00_0000);
    let text = count.to_string();
    let w = p.measure(&style, &text).max(8.0 * k) + 8.0 * k;
    let h = 16.0 * k;
    let badge = crate::draw::Rect::new(r.right() - w / 2.0, r.y - h / 2.0, w, h);
    p.fill_as_is(badge, GROUP_BADGE);
    p.outline(badge, k, kit::SELECT_GLOW);
    p.text_in(&style, badge, paint::Align::Centre, &text);
}

/// Places on screen an item can be let go on, each with whose it is.
type Places<'a, T> = &'a [(crate::draw::Rect, T)];

/// The drag's frame: it becomes a drag once the pointer moves; while it is one its icon follows
/// the pointer; and the release either clicks what was pressed or drops what is in hand.
fn drag_step(
    p: &mut paint::Painter<'_>,
    ctx: &mut kit::Ctx<'_>,
    (drop_slots, named): (Places<'_, u32>, Places<'_, pyreal_primitives::ObjectId>),
    on_top: Option<&str>,
    part: Option<(pyreal_primitives::ObjectId, u32, u32)>,
    group: &[&game::Item],
    out: &mut Outcome,
) {
    let Some(drag) = ctx.drag.as_mut() else {
        return;
    };
    // The kit's share of the context, beside what is in hand.
    let (mx, my) = ctx.kit.input.mouse;
    if !drag.active
        && ctx.kit.input.down[0]
        && ((mx - drag.origin.0).abs() > DRAG_THRESHOLD
            || (my - drag.origin.1).abs() > DRAG_THRESHOLD)
    {
        drag.active = true;
        // A shortcut picked up leaves its slot at once, as the game's own bar does; a drop that
        // lands nowhere leaves it removed.
        if drag.from_shortcut.is_some() {
            out.requests.push(UiRequest::RemoveShortcut(drag.item));
        }
    }
    if drag.active {
        ctx.kit.input.captured = true;
        let icon = drag_picture(p, drag);
        if group.is_empty() {
            if let Some(icon) = icon {
                draw_lifted(p, &icon, (mx, my));
            } else if let Some(b) = &drag.button {
                let r = lifted_rect(p.scale, (mx, my));
                panels::command_buttons::draw_tile(p, r, b.colour, b.letter);
            }
        } else {
            let behind: Vec<_> = group
                .iter()
                .filter(|i| i.id != drag.item)
                .take(2)
                .filter_map(|i| p.art.ac_item_drag(i))
                .collect();
            draw_group_lifted(p, icon.as_ref(), &behind, group.len(), (mx, my));
        }
    }
    if ctx.input.down[0] {
        return;
    }
    let Some(drag) = ctx.drag.take() else {
        return;
    };
    if !drag.active {
        out.requests.extend(drag.on_click);
        // A command button clicked sends its one line.
        if let Some(b) = drag.button.filter(|b| b.send) {
            out.send_button(b.line, b.ask);
        }
        return;
    }
    // A shortcut slot under a window, a box, a menu or another part of the HUD kept on top is not
    // where the drop lands.
    let covered = match on_top {
        Some(part) => part != "hotbars",
        None => {
            ctx.drops
                .iter()
                .any(|(r, t)| t.is_none() && r.contains(mx, my))
                || ctx
                    .input
                    .popups_last
                    .iter()
                    .any(|p| p.rect.contains(mx, my))
        }
    };
    let slot = drop_slots
        .iter()
        .filter(|_| !covered)
        .find(|(r, _)| r.contains(mx, my))
        .map(|(_, s)| *s);
    // A drop on a cross hotbar slot binds what was dropped there.
    if let Some((_, Some(kit::Drop::CrossSlot(index)))) =
        ctx.drops.iter().rev().find(|(r, _)| r.contains(mx, my))
    {
        let bind = match (drag.command, drag.stance, drag.spell) {
            (Some(c), _, _) => hud::cross::CrossBind::Command(c),
            (None, Some(act), _) => hud::cross::CrossBind::Power(act),
            (None, None, Some(id)) => hud::cross::CrossBind::Spell(id),
            (None, None, None) => hud::cross::CrossBind::Item(drag.item),
        };
        out.cross_bind = Some((*index, bind));
        return;
    }
    // A command button lands on a shortcut bar slot; one picked up from the bar and dropped
    // anywhere else leaves it.
    if let Some(b) = &drag.button {
        if slot.is_some() || b.from_slot.is_some() {
            out.button_place = Some((b.id, b.from_slot, slot));
        }
        return;
    }
    // A stance control or a plugin's command lands nowhere but on a cross hotbar slot.
    if drag.stance.is_some() || drag.command.is_some() {
        return;
    }
    // A spell lands in the spell bar slot it is dropped on; one picked up from the bar and
    // dropped anywhere else leaves it. The HUD keeps where each stands.
    if let Some(spell_id) = drag.spell {
        let to = match ctx.drops.iter().rev().find(|(r, _)| r.contains(mx, my)) {
            Some((_, Some(kit::Drop::SpellSlot { tab, index }))) => Some((*tab, *index)),
            _ => None,
        };
        if to.is_some() || drag.from_spell_slot.is_some() {
            out.spell_place = Some((spell_id, drag.from_spell_slot, to));
        }
        return;
    }
    // A drop on a window: its slot, its container, or nothing.
    let zone = ctx
        .drops
        .iter()
        .rev()
        .find(|(r, _)| r.contains(mx, my))
        .map(|(_, t)| *t);
    if slot.is_none() {
        if let Some(target) = zone {
            if let (Some(target), None) = (target, drag.from_shortcut) {
                let part = part
                    .filter(|&(id, split, max)| id == drag.item && split < max)
                    .map(|(_, split, max)| (split, max));
                out.requests.extend(target.request(drag.item, part));
                // What was dropped is selected, wherever it went.
                out.requests.push(UiRequest::Select(drag.item));
            }
            return;
        }
    }
    if let Some(slot) = slot {
        out.item_on_bar = Some((slot, drag.from_shortcut));
    }
    match (slot, drag.from_shortcut) {
        (Some(slot), Some(from)) => out.requests.push(UiRequest::DragDrop {
            item: drag.item,
            target: pyreal_client_contract::view::DropTarget::ShortcutAlias {
                slot,
                from: i32::try_from(from).unwrap_or(-1),
            },
        }),
        (Some(slot), None) => out.requests.push(UiRequest::DragDrop {
            item: drag.item,
            target: pyreal_client_contract::view::DropTarget::ShortcutSlot(slot),
        }),
        // Let go outside the window, it is on nothing of the game's.
        (None, None)
            if !ctx.hot && mx >= 0.0 && my >= 0.0 && mx < p.screen.0 && my < p.screen.1 =>
        {
            // The names nearest the player are drawn last, over the others.
            let onto = named.iter().rev().find(|(r, _)| r.contains(mx, my));
            out.requests.push(UiRequest::DragDrop {
                item: drag.item,
                target: onto.map_or(
                    pyreal_client_contract::view::DropTarget::World,
                    |(_, id)| pyreal_client_contract::view::DropTarget::Object(*id),
                ),
            });
            out.requests.push(UiRequest::Select(drag.item));
        }
        _ => {}
    }
}

/// What follows the pointer while `drag` is in hand: an item's drag picture, a spell's composed
/// icon, or the bare icon.
fn drag_picture(p: &paint::Painter<'_>, drag: &Drag) -> Option<crate::art::Sprite> {
    if let Some(item) = &drag.look {
        if let Some(s) = p.art.ac_item_drag(item) {
            return Some(s);
        }
    }
    if let (Some(icon), Some((power, bitfield))) = (drag.icon, drag.spell_look) {
        if let Some(s) = p.art.ac_spell(icon, power, bitfield) {
            return Some(s);
        }
    }
    if drag.component {
        return drag.icon.and_then(|d| p.art.ac_component(d));
    }
    drag.icon.and_then(|d| p.art.ac_icon(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is carried is drawn as its picture alone: no slot, frame or shadow under it, even
    /// with the interface's own slot art there to draw one.
    #[test]
    fn a_carried_thing_is_its_picture_alone_with_no_slot_under_it() {
        let pieces = crate::pieces::Pieces::built_in();
        let art = crate::art::Art::new(std::sync::Arc::new(pieces));
        assert!(
            art.has_piece("slot.empty"),
            "a slot to draw, were one drawn"
        );
        let mut list = crate::draw::DrawList::default();
        let mut p = paint::Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let icon = crate::art::Sprite {
            tex: 7_777,
            src: crate::draw::Rect::new(0.0, 0.0, 32.0, 32.0),
            w: 32.0,
            h: 32.0,
            scale: 1.0,
        };
        draw_lifted(&mut p, &icon, (400.0, 300.0));
        let drawn: Vec<_> = list.quads.iter().map(|q| q.tex).collect();
        assert_eq!(drawn, [Some(7_777)], "the picture and nothing else");
        let alpha = list.quads[0].colour >> 24;
        assert!(
            (100..220).contains(&alpha),
            "what is under it shows through: {alpha}"
        );
    }

    /// A carried group fans two of the others behind the one held, each fainter, and counts
    /// them all in a badge.
    #[test]
    fn a_carried_group_fans_two_more_behind_the_one_held_and_counts_them() {
        let art = crate::art::Art::new(std::sync::Arc::new(crate::pieces::Pieces::built_in()));
        let mut list = crate::draw::DrawList::default();
        let mut p = paint::Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (800.0, 600.0),
            fade: 1.0,
        };
        let sprite = |tex| crate::art::Sprite {
            tex,
            src: crate::draw::Rect::new(0.0, 0.0, 32.0, 32.0),
            w: 32.0,
            h: 32.0,
            scale: 1.0,
        };
        let behind = [sprite(9_002), sprite(9_003), sprite(9_004)];
        draw_group_lifted(&mut p, Some(&sprite(9_001)), &behind, 5, (400.0, 300.0));
        let pictures: Vec<_> = list
            .quads
            .iter()
            .filter(|q| matches!(q.tex, Some(9_001..=9_004)))
            .map(|q| (q.tex.unwrap_or(0), q.colour >> 24))
            .collect();
        assert_eq!(
            pictures.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            [9_003, 9_002, 9_001],
            "two behind, the farthest first, then the one held"
        );
        assert!(pictures[0].1 < pictures[1].1 && pictures[1].1 < pictures[2].1);
        assert!(
            list.quads.iter().any(|q| q.colour == GROUP_BADGE),
            "the count's badge"
        );
    }
}
