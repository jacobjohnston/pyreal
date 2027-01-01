//! The Navigation window: RynthAi's Navigation tab (RynthSuite `rc/2026.11.next`, RynthCore's
//! `NavFace.cs`) over the route Hunting a route follows.
//!
//! One `.nav` route is open: its file, its end (once, a loop, there and back), its steps. Steps
//! are added where the character stands, recorded as it walks, edited, moved and deleted; the
//! route is saved, saved under a name, renamed, deleted; the hunt is started, stopped and sent to
//! a step. Beside the list a map shows the route, the breadcrumb trail and the character.
//!
//! It is drawn in RynthSuite's flat look at the dashboard's Size, in five bands: the status with
//! Start and its menu, the route bar with the Route menu, the step list and its map, the selected
//! step's bar, and the add bar with the Add Step menu.
//!
//! The window only draws and asks: its changes go out as the Automation window's
//! [`CombatRequest::Nav`] (and a [`AutomationRequest::Switch`] for Start and Stop), and what the
//! client holds comes in as a [`NavView`]. What can't be done now is greyed and says why.

mod draw;
mod ground;
mod pen;
pub mod underground;

use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::{AutomationRequest, CombatRequest};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::input::vk;
use crate::ui::kit::Ctx;
use crate::ui::paint::{Align, Painter};

pub use draw::TO_WAYPOINT;
pub use ground::metres as map_metres;
use pen::{Pen, Typing};

/// How a route ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NavEnd {
    /// Walked once, stopping at the last step.
    Once,
    /// Started over after the last step.
    #[default]
    Loop,
    /// Turned back at each end.
    BackAndForth,
    /// No steps: a player to follow.
    Follow,
}

/// A step's kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NavKind {
    #[default]
    Point,
    Checkpoint,
    Portal,
    Recall,
    /// A carried item used, which sends the character somewhere.
    Item,
    Pause,
    Chat,
    Vendor,
    Npc,
    Jump,
    /// A kind this client reads but does not walk.
    Other,
}

/// A place in the world to a centimetre: metres times a hundred east and north of the world's
/// south-west corner, and up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MapSpot {
    pub east: i32,
    pub north: i32,
    pub up: i32,
}

impl MapSpot {
    /// The spot `east`, `north` and `up` metres.
    #[must_use]
    pub fn of(east: f64, north: f64, up: f64) -> Self {
        let cm = |m: f64| pyreal_primitives::num::to_i32_f64((m * 100.0).round());
        Self {
            east: cm(east),
            north: cm(north),
            up: cm(up),
        }
    }

    /// Metres east, north and up.
    #[must_use]
    pub fn metres(self) -> (f64, f64, f64) {
        let m = |cm: i32| f64::from(cm) / 100.0;
        (m(self.east), m(self.north), m(self.up))
    }
}

/// One step as the window lists it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavPointView {
    /// Its number, kept through every edit.
    pub id: u64,
    pub kind: NavKind,
    /// "Waypoint", "Portal: Portal to Yaraq".
    pub label: String,
    /// Where, or what it holds.
    pub detail: String,
    /// Its map coordinates, north-south and east-west.
    pub at: Option<(f32, f32)>,
    /// Its place and height, for the Dungeon Map.
    pub spot: Option<MapSpot>,
    /// A portal step's landing, where it is known.
    pub exit: Option<MapSpot>,
    /// A wait's length, milliseconds.
    pub ms: u32,
    /// A chat step's line.
    pub text: String,
    /// A jump's facing in degrees, its power in percent and whether it walks.
    pub heading: u32,
    pub power: u32,
    pub shift: bool,
    /// A recall's spell.
    pub spell: u32,
    /// What Hunting a route will do with it that the player may not expect.
    pub warn: Option<String>,
}

/// The object selected in the game, for a step that uses it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavPicked {
    pub name: String,
    pub portal: bool,
    pub vendor: bool,
    /// A person to use (an NPC, or a vendor).
    pub person: bool,
    /// Its place is known, for a waypoint where it stands.
    pub placed: bool,
    /// Another player, who can be followed.
    pub player: bool,
}

/// The area Hunting an area keeps to: where it started and how far from there it may roam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavHuntArea {
    /// The middle's map coordinates, north-south and east-west.
    pub at: (f32, f32),
    /// The middle's place and height.
    pub spot: MapSpot,
    /// How far from the middle it may roam, metres (RynthAi's Hunt Radius, whose yards are
    /// metres).
    pub radius_metres: f32,
}

/// What the client holds for the window.
#[derive(Debug, Clone, PartialEq)]
pub struct NavView {
    pub in_world: bool,
    /// The file it was opened from or saved as; `None` for a new route.
    pub file: Option<String>,
    /// Its name as shown.
    pub name: String,
    /// It is the route to the waypoint, walked with no file.
    pub to_waypoint: bool,
    /// Changed since it was opened or saved.
    pub dirty: bool,
    /// The route files in the routes folder.
    pub routes: Vec<String>,
    pub end: NavEnd,
    /// The player a follow route follows.
    pub follow_target: Option<String>,
    pub points: Vec<NavPointView>,
    /// The step Hunting a route walks to next, by place.
    pub next: Option<usize>,
    /// The route open is the one Hunting a route follows.
    pub hunts: bool,
    /// Hunting a route is on.
    pub running: bool,
    /// What Follow is doing, while it is on.
    pub following: Option<String>,
    /// Why Follow can't be switched on, by the world or a plugin holding it.
    pub follow_refused: Option<String>,
    /// Hunting a route has no route chosen to walk.
    pub no_route: bool,
    /// While a meta is on, what it chose.
    pub meta_says: Option<String>,
    /// How far the hunt has got, in a sentence.
    pub progress: String,
    /// What the last edit said.
    pub said: Option<String>,
    pub can_undo: bool,
    /// Points taken so far, while recording.
    pub recording: Option<usize>,
    /// Metres between recorded points, in tenths.
    pub spacing_tenths: u32,
    pub crumbs_on: bool,
    /// The breadcrumbs, oldest first: north-south, east-west, and whether a teleport came just
    /// before.
    pub crumbs: Vec<(f32, f32, bool)>,
    /// Where the character stands, north-south and east-west.
    pub here: Option<(f32, f32)>,
    /// The object selected in the game.
    pub picked: Option<NavPicked>,
    /// The character stands indoors, where a route can be made of the rooms.
    pub in_dungeon: bool,
    /// A route of the dungeon's patrol lap is waited for.
    pub rooms_waited: bool,
    /// How near a step counts as reached, in tenths of a metre.
    pub reach_tenths: u32,
    /// The recall spells a recall step can cast, with their names.
    pub recalls: Vec<(u32, String)>,
    /// Why Hunting a route can't be switched on, by the world or a plugin holding it.
    pub run_refused: Option<String>,
    /// While Hunting an area is on with a Hunt Radius, the area it keeps to.
    pub hunt_area: Option<NavHuntArea>,
}

impl Default for NavView {
    fn default() -> Self {
        Self {
            in_world: false,
            file: None,
            name: "New route".into(),
            to_waypoint: false,
            dirty: false,
            routes: Vec::new(),
            end: NavEnd::Loop,
            follow_target: None,
            points: Vec::new(),
            next: None,
            hunts: false,
            running: false,
            following: None,
            follow_refused: None,
            no_route: false,
            meta_says: None,
            progress: String::new(),
            said: None,
            can_undo: false,
            recording: None,
            spacing_tenths: 50,
            crumbs_on: true,
            crumbs: Vec::new(),
            here: None,
            picked: None,
            in_dungeon: false,
            rooms_waited: false,
            reach_tenths: 20,
            recalls: Vec::new(),
            run_refused: None,
            hunt_area: None,
        }
    }
}

/// Where a new step goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavAt {
    End,
    Before(u64),
    After(u64),
}

/// A step the window adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavNewStep {
    /// A waypoint where the character stands.
    Point,
    Checkpoint,
    /// The portal selected in the game.
    Portal,
    Recall(u32),
    /// A wait, milliseconds.
    Pause(u32),
    Chat(String),
    /// A jump facing where the character faces, at 30 percent.
    Jump,
    /// The vendor selected in the game.
    Vendor,
    /// The person selected in the game.
    Npc,
    /// A waypoint where the selected object stands.
    AtTarget,
    /// A waypoint where the character stands, fitted between the steps nearest it.
    Fitted,
}

/// What the window asks of the route open in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavRequest {
    New,
    /// Follow the player of this name, or the fellowship's leader for none.
    Follow(Option<String>),
    /// Follow off.
    FollowOff,
    /// The route file of this name opened, and followed by Hunting a route.
    Open(String),
    Save,
    /// Saved under this name, and followed. Refused when another route has the name.
    SaveAs(String),
    /// Saved under this name over the route that has it, whose old copy is kept.
    SaveOver(String),
    Rename(String),
    /// The route file of this name deleted.
    Delete(String),
    End(NavEnd),
    Add(NavNewStep, NavAt),
    Remove(Vec<u64>),
    /// Moved this many places down (up when negative).
    Move(Vec<u64>, i32),
    Duplicate(Vec<u64>),
    /// The step moved to where the character stands.
    MoveToMe(u64),
    /// A waypoint at a spot picked on the Dungeon Map.
    AddOnMap(MapSpot, NavAt),
    /// The step moved to a spot picked on the Dungeon Map.
    MoveOnMap(u64, MapSpot),
    Chat(u64, String),
    /// A wait's length, milliseconds.
    Pause(u64, u32),
    /// A jump's facing (degrees), power (percent) and walk.
    Jump {
        id: u64,
        heading: u32,
        power: u32,
        shift: bool,
    },
    /// The jump step faced the way the character faces (RynthAi's Mine).
    JumpMine(u64),
    /// The jump step tried where the character stands.
    TryJump(u64),
    Recall(u64, u32),
    Reverse,
    /// RynthAi's Simplify: waypoints within this many tenths of a metre of the line kept taken
    /// out.
    Tidy(u32),
    Clear,
    Undo,
    Record(bool),
    /// Metres between recorded points, in tenths.
    Spacing(u32),
    /// Hunting a route walks to this step next.
    GoTo(u64),
    /// Hunting a route goes on from the step nearest the character.
    Nearest,
    /// Hunting a route starts over at the first step.
    Restart,
    Crumbs(bool),
    ClearCrumbs,
    /// The route made from the breadcrumb trail; the other way round to walk back.
    TrailToRoute {
        back: bool,
    },
    /// The route made from the rooms of the dungeon the character is in.
    DungeonRoute,
    /// A new route of these steps, each at its spot, walked once and not saved (Navigate's
    /// plan), with the window's line.
    NewRoute {
        steps: Vec<PlannedStep>,
        said: String,
        /// The route to the waypoint, which Hunting a route follows with no file.
        to_waypoint: bool,
    },
}

/// A planned step, its spot, and the dungeon cell it stands in when it is in one.
pub type PlannedStep = (NavPlanned, MapSpot, Option<u32>);

/// A step of a route made whole at once (Navigate's plan).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavPlanned {
    Point,
    /// Use the portal of this name, or talk to the person of it who sends the character on
    /// (`sender`); it lets out at `exit`.
    Portal {
        name: String,
        exit: MapSpot,
        sender: bool,
    },
    /// Cast this recall spell; it lands at `lands`.
    Recall {
        spell: u32,
        lands: MapSpot,
    },
    /// Use this carried item, which sends the character by `recall`; it lands at `lands`.
    Item {
        name: String,
        recall: pyreal_navigation::Recall,
        lands: MapSpot,
    },
    Chat(String),
    /// A wait for a command recall, milliseconds, at the spot it lands on.
    Pause(u32),
}

/// A list or menu a control of the window opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pop {
    /// The route files.
    Routes,
    /// The recall spells, for the step of this number.
    Recall(u64),
    /// Simplify's tolerances.
    Tidy,
    /// What can be done with the step of this number (its right-click menu).
    Step(u64),
    /// Start's menu: where the route starts or goes on from.
    Start,
    /// What is done to the whole route.
    Route,
    /// The steps added by kind.
    Add,
}

/// A name being typed for Save As or Rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    SaveAs,
    Rename,
}

/// The wait a Wait step is added with, milliseconds.
pub const NEW_WAIT_MS: u32 = 3000;
/// Simplify's tolerances, tenths of a metre (RynthAi's 0.2 to 10 metres).
pub const TIDY: [u32; 6] = [2, 5, 10, 20, 50, 100];
/// A recorded point's spacing, tenths of a metre (RynthAi's 1 to 50 metres).
pub const SPACING: (u32, u32) = (10, 500);

/// How the map beside the step list is zoomed and moved from its fit.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MapZoom {
    /// Notches of zoom from the fit: in above 0, out below.
    pub notches: i32,
    /// The part of a notch the wheel has turned past the last whole one.
    turned: f32,
    /// Metres east and north the middle is moved from the fit's.
    pub pan: (f32, f32),
    /// Where the pointer was in a drag under way.
    drag: Option<(f32, f32)>,
    /// Whether it was zoomed over a dungeon, to start again over the world and back.
    indoors: Option<bool>,
    /// The most notches out it may go now: outdoors, as far as the world map reaches.
    pub least: i32,
    /// The dungeon level chosen with Up and Down; `None` is the player's.
    pub level: Option<usize>,
    /// Whether a route was open, to fit the map again when one opens or ends.
    routed: Option<bool>,
    /// The map chosen with World or Dungeon; `None` lets the route choose.
    pub pick: Option<MapPick>,
    /// Here: the map is centred on the player and follows them.
    pub follow: bool,
}

/// The map the World and Dungeon keys choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapPick {
    World,
    Dungeon,
}

impl MapZoom {
    /// Times the fit's pixels a metre.
    #[must_use]
    pub fn times(&self) -> f32 {
        ground::NOTCH.powi(self.notches)
    }

    /// The whole notches a wheel turned `by` more has come to: a trackpad sends small parts of one.
    fn whole(&mut self, by: f32) -> i32 {
        if self.turned * by < 0.0 {
            self.turned = 0.0;
        }
        self.turned += by;
        let whole = (self.turned + self.turned.signum() * 1e-4).trunc();
        self.turned -= whole;
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few notches.
        {
            whole as i32
        }
    }

    /// Zoomed `by` notches; back at the fit, the map fits the route again.
    pub fn notch(&mut self, by: i32) {
        self.notches = (self.notches + by).clamp(self.least.min(0), ground::NOTCHES.1);
        if self.notches == 0 {
            self.pan = (0.0, 0.0);
        }
    }
}

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct NavigationPanel {
    /// What the client last said.
    pub view: NavView,
    /// A line the interface says in the window's foot, over the client's, until the client says
    /// another (Navigate finding no way).
    pub note: Option<String>,
    /// The steps selected, by number, in the order chosen.
    pub selected: Vec<u64>,
    /// Save As or Rename waits for a name.
    pub naming: Option<Naming>,
    /// Delete waits for a yes; Clear waits for a yes.
    pub confirm_delete: bool,
    pub confirm_clear: bool,
    /// Save As waits for a yes to write over the route of this name.
    pub confirm_replace: Option<String>,
    /// A step was added whose value is set in the step bar: it is selected when it comes.
    select_added: Option<Vec<u64>>,
    popup: Option<(Pop, Rect)>,
    popup_rect: Option<Rect>,
    popup_scroll: f32,
    list_scroll: f32,
    /// The step list has the keyboard's Delete and Ctrl+Z: it was pressed in last.
    list_focus: bool,
    /// Where the step list was drawn last.
    list_area: Option<Rect>,
    typing: Vec<Typing>,
    /// The list scrolls to show the step walked to next when it changes.
    followed_next: Option<usize>,
    /// How the map is zoomed and moved.
    pub map_zoom: MapZoom,
    /// Where the map stood and the steps it drew this frame, by number and where, for tests.
    pub map_view: Option<crate::ui::dungeon_view::View>,
    pub map_steps: Vec<(u64, (f32, f32))>,
    /// The dungeon rooms of the landblocks the route's steps stand in.
    pub underground: underground::Underground,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window showed this frame, for tests.
    pub texts: Vec<String>,
}

/// The Z key.
const Z: usize = 0x5A;

/// The keys the step list acts on while it has the keyboard: Delete, Backspace and Ctrl+Z.
#[must_use]
pub fn step_list_key(key: usize, ctrl: bool) -> bool {
    key == vk::DELETE || key == vk::BACK || (ctrl && key == Z)
}

impl NavigationPanel {
    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        !self.typing.is_empty()
    }

    /// The step list has the keyboard: Delete, Backspace and Ctrl+Z are its own.
    #[must_use]
    pub fn has_keys(&self) -> bool {
        self.list_focus
    }

    /// Whether `key` going down, with Ctrl held or not, is the step list's and not the game's.
    #[must_use]
    pub fn takes_key(&self, key: usize, ctrl: bool) -> bool {
        self.list_focus && step_list_key(key, ctrl)
    }

    /// Escape is the window's own: it leaves a box, a list or a question.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing()
            || self.popup.is_some()
            || self.naming.is_some()
            || self.confirm_delete
            || self.confirm_clear
            || self.confirm_replace.is_some()
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.list_focus = false;
        self.list_area = None;
        self.typing.clear();
        self.popup = None;
        self.popup_rect = None;
        self.naming = None;
        self.confirm_delete = false;
        self.confirm_clear = false;
        self.confirm_replace = None;
        self.map_zoom = MapZoom::default();
    }

    /// What the client holds now.
    pub fn set_view(&mut self, view: NavView) {
        // A selection of steps gone is let go.
        self.selected
            .retain(|id| view.points.iter().any(|p| p.id == *id));
        // The step just added for its value to be set is selected.
        if let Some(before) = &self.select_added {
            if let Some(p) = view.points.iter().find(|p| !before.contains(&p.id)) {
                self.selected = vec![p.id];
                self.select_added = None;
            }
        }
        if view.said != self.view.said {
            self.note = None;
        }
        self.view = view;
    }

    /// The step selected last, by number.
    #[must_use]
    pub fn current(&self) -> Option<u64> {
        self.selected.last().copied()
    }
}

impl Windows {
    /// The Navigation window's body.
    pub(super) fn navigation_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let a = &self.automation.view;
        let route = BotFeature::CombatRoute;
        let refusal = |f: BotFeature| {
            let gate = super::automation::feature_gate(state, &a.gate_context, f);
            if gate.is_refused() {
                return gate
                    .sentence()
                    .or_else(|| Some("Blocked by the server.".to_owned()));
            }
            let held = a.features.get(&f).filter(|v| v.held)?;
            Some(format!(
                "{} runs it: it is held until that lets go.",
                held.holder.as_deref().unwrap_or("A plugin")
            ))
        };
        let refused = refusal(route);
        let follow_refused = refusal(BotFeature::Follow);
        let running = a.features.get(&route).is_some_and(|v| v.on);
        let places = self.world_places(p.art, state);
        let size = self.drawn_size();
        let panel = &mut self.navigation;
        let steps: Vec<(f32, f32)> = panel.view.points.iter().filter_map(|p| p.at).collect();
        panel
            .underground
            .follow(crate::art::AcArt::ac_data(p.art), &steps);
        panel.view.running = running;
        panel.view.run_refused = refused;
        panel.view.follow_refused = follow_refused;
        if !state.in_world {
            panel.view.in_world = false;
        }
        panel.controls.clear();
        panel.texts.clear();
        panel.map_steps.clear();
        panel.map_view = None;
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        // At the dashboard's size, as every RynthSuite view.
        let time = ctx.time;
        let mut pen = Pen {
            ui: Ui::with_theme(p, ctx, size, theme),
            s: panel,
            g: ground::Ground {
                state,
                map: &mut self.map_view,
                dungeon: &mut self.dungeon,
                discovery: &mut self.discovery,
                places,
                time,
            },
            asks: Vec::new(),
            run: None,
            waypoint: self.waypoints.active.is_some(),
            to_waypoint: false,
        };
        pen.frame(body);
        pen.ui.flush_text();
        let Pen {
            ui,
            asks,
            run,
            to_waypoint,
            ..
        } = pen;
        // To Waypoint is planned afresh from where the character stands.
        if to_waypoint {
            self.navigate.replan = true;
        }
        let (controls, texts, tip) = ui.finish();
        self.navigation.controls = controls;
        self.navigation.texts.extend(texts);
        if self.tip.is_none() {
            self.tip = tip;
        }
        // Start also follows the route open and starts RynthSuite; Stop ends navigation.
        match run {
            Some(true) => self.automation.request(AutomationRequest::NavStart),
            Some(false) => self.stop_navigate_walk(),
            None => {}
        }
        for ask in asks {
            self.automation.combat_request(CombatRequest::Nav(ask));
        }
    }
}

impl Pen<'_, '_, '_, '_> {
    fn frame(&mut self, body: Rect) {
        if !self.s.view.in_world {
            self.s.popup = None;
            let dim = self.ui.t.dim;
            self.text(
                body,
                Face::Narrow11,
                dim,
                Align::Centre,
                "No character in the world.",
            );
            return;
        }
        self.escape();
        self.list_focus();
        self.list_keys();
        let covered = self.cover();
        self.body(body);
        self.uncover(covered);
        self.popups(body);
    }

    /// Escape outside a box closes the list or the question open.
    fn escape(&mut self) {
        if self.s.typing() || !self.ui.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        if self.s.popup.is_some() {
            self.s.popup = None;
        } else if self.s.naming.is_some() {
            self.s.naming = None;
        } else if self.s.confirm_delete || self.s.confirm_clear || self.s.confirm_replace.is_some()
        {
            self.s.confirm_delete = false;
            self.s.confirm_clear = false;
            self.s.confirm_replace = None;
        } else {
            return;
        }
        self.ui.ctx.input.take_key(vk::ESCAPE);
    }

    /// A press in the step list gives it Delete and Ctrl+Z; one anywhere else takes them away.
    /// Taken before any control of the window takes the press.
    fn list_focus(&mut self) {
        let input = &*self.ui.ctx.input;
        if input.pressed[0] || input.pressed[1] {
            let area = self.s.list_area.take();
            self.s.list_focus = area.is_some_and(|a| input.hover(&a));
        }
    }

    /// Delete removes the selected steps and Ctrl+Z undoes, while the step list has the focus
    /// and no box has the keyboard.
    fn list_keys(&mut self) {
        if !self.s.list_focus || self.s.typing() || self.s.naming.is_some() {
            return;
        }
        let input = &mut *self.ui.ctx.input;
        if input.text_focus || input.edit.held() {
            return;
        }
        if input.ctrl && input.keys.contains(&Z) {
            input.take_key(Z);
            if self.s.view.can_undo {
                self.ask(NavRequest::Undo);
            }
            return;
        }
        let delete = input.take_key(vk::DELETE) | input.take_key(vk::BACK);
        if delete && !self.s.selected.is_empty() && self.steps_why().is_none() {
            let chosen = std::mem::take(&mut self.s.selected);
            self.ask(NavRequest::Remove(chosen));
        }
    }

    /// Opens the list `pop` under `anchor`.
    fn open(&mut self, pop: Pop, anchor: Rect) {
        self.s.popup = Some((pop, anchor));
        self.s.popup_scroll = 0.0;
    }

    /// Where a new step goes: after the step selected, else at the end.
    fn at(&self) -> NavAt {
        self.s.current().map_or(NavAt::End, NavAt::After)
    }

    /// Adds a step of `kind`; one whose value is set in the step bar is selected when it comes.
    fn add(&mut self, kind: NavNewStep, select: bool) {
        let at = self.at();
        if select {
            self.s.select_added = Some(self.s.view.points.iter().map(|p| p.id).collect());
        }
        self.ask(NavRequest::Add(kind, at));
    }

    /// Asks for `r`.
    fn ask(&mut self, r: NavRequest) {
        self.asks.push(r);
    }
}
