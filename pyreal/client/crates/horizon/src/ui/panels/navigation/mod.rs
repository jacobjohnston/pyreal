//! The Navigation window: RynthAi's Navigation tab (RynthSuite `rc/2026.11.next`, RynthCore's
//! `NavFace.cs`) over the route Hunting a route follows.
//!
//! One `.nav` route is open: its file, its end (once, a loop, there and back), its steps. Steps
//! are added where the character stands, recorded as it walks, edited, moved and deleted; the
//! route is saved, saved under a name, renamed, deleted; the hunt is started, stopped and sent to
//! a step. Beside the list a map shows the route, the breadcrumb trail and the character.
//!
//! The window only draws and asks: its changes go out as the Automation window's
//! [`CombatRequest::Nav`] (and a [`AutomationRequest::Switch`] for Start and Stop), and what the
//! client holds comes in as a [`NavView`]. Where Pyreal has nothing behind one of RynthAi's
//! controls it is drawn greyed and says why.

mod draw;
mod pen;

use pyreal_plugin_api::BotFeature;
use pyreal_rynthai_panel::theme::Theme;

use super::automation::{AutomationRequest, CombatRequest, ReachAsk};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::input::vk;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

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
    Pause,
    Chat,
    Vendor,
    Npc,
    Jump,
    /// A kind this client reads but does not walk.
    Other,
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
}

/// What the client holds for the window.
#[derive(Debug, Clone, PartialEq)]
pub struct NavView {
    pub in_world: bool,
    /// The file it was opened from or saved as; `None` for a new route.
    pub file: Option<String>,
    /// Its name as shown.
    pub name: String,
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
    /// A route of the dungeon's rooms is waited for.
    pub rooms_waited: bool,
    /// How near a step counts as reached, in tenths of a metre.
    pub reach_tenths: u32,
    /// The recall spells a recall step can cast, with their names.
    pub recalls: Vec<(u32, String)>,
    /// Why Hunting a route can't be switched on, by the world or a plugin holding it.
    pub run_refused: Option<String>,
}

impl Default for NavView {
    fn default() -> Self {
        Self {
            in_world: false,
            file: None,
            name: "New route".into(),
            dirty: false,
            routes: Vec::new(),
            end: NavEnd::Loop,
            follow_target: None,
            points: Vec::new(),
            next: None,
            hunts: false,
            running: false,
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
    /// The route file of this name opened, and followed by Hunting a route.
    Open(String),
    Save,
    /// Saved under this name, and followed.
    SaveAs(String),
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
    Recall(u64, u32),
    Reverse,
    /// Points on a straight line within this many tenths of a metre taken out.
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
}

/// Where new steps go, as the window's choice says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Insert {
    /// After the step selected (RynthAi's Below).
    #[default]
    After,
    /// Before it (Above).
    Before,
    /// At the end.
    End,
}

/// A list a box of the window opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pop {
    /// The route files.
    Routes,
    /// The recall spells, for the step of this number, or a new one.
    Recall(Option<u64>),
    /// Tidy Up's tolerances.
    Tidy,
    /// What can be done with the step of this number (its right-click menu).
    Step(u64),
}

/// A name being typed for Save As or Rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    SaveAs,
    Rename,
}

/// RynthAi's Wait tiles, seconds.
pub const WAITS: [u32; 7] = [1, 3, 5, 10, 15, 30, 60];
/// Tidy Up's tolerances, tenths of a metre (RynthAi's 0.5 to 5 metres).
pub const TIDY: [u32; 5] = [5, 10, 20, 30, 50];
/// A recorded point's spacing, tenths of a metre (RynthAi's 1 to 50 metres).
pub const SPACING: (u32, u32) = (10, 500);
/// A step's reach, tenths of a metre.
pub const REACH: (u32, u32) = (5, 200);

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct NavigationPanel {
    /// What the client last said.
    pub view: NavView,
    /// The steps selected, by number, in the order chosen.
    pub selected: Vec<u64>,
    /// Where new steps go.
    pub insert: Insert,
    /// Save As or Rename waits for a name.
    pub naming: Option<Naming>,
    /// Delete waits for a yes; Clear waits for a yes.
    pub confirm_delete: bool,
    pub confirm_clear: bool,
    /// The wait a Wait step is added with, seconds, and the line a Chat step is added with.
    pub wait_seconds: u32,
    pub chat_line: String,
    /// The recall a Recall step is added with.
    pub recall: Option<u32>,
    popup: Option<(Pop, Rect)>,
    popup_rect: Option<Rect>,
    popup_scroll: f32,
    list_scroll: f32,
    typing: Vec<Typing>,
    /// The list scrolls to show the step walked to next when it changes.
    followed_next: Option<usize>,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window showed this frame, for tests.
    pub texts: Vec<String>,
}

impl NavigationPanel {
    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        !self.typing.is_empty()
    }

    /// Escape is the window's own: it leaves a box, a list or a question.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing()
            || self.popup.is_some()
            || self.naming.is_some()
            || self.confirm_delete
            || self.confirm_clear
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.typing.clear();
        self.popup = None;
        self.popup_rect = None;
        self.naming = None;
        self.confirm_delete = false;
        self.confirm_clear = false;
    }

    /// What the client holds now.
    pub fn set_view(&mut self, view: NavView) {
        // A selection of steps gone is let go.
        self.selected
            .retain(|id| view.points.iter().any(|p| p.id == *id));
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
        let gate = super::automation::feature_gate(state, &a.gate_context, route);
        let held = a
            .features
            .get(&route)
            .and_then(|v| v.held.then(|| v.holder.clone()));
        let refused = if gate.is_refused() {
            gate.sentence()
                .or_else(|| Some("This world doesn't allow it.".to_owned()))
        } else {
            held.map(|h| {
                format!(
                    "{} runs it: it is held until that lets go.",
                    h.unwrap_or_else(|| "A plugin".to_owned())
                )
            })
        };
        let running = a.features.get(&route).is_some_and(|v| v.on);
        let panel = &mut self.navigation;
        panel.view.running = running;
        panel.view.run_refused = refused;
        if !state.in_world {
            panel.view.in_world = false;
        }
        panel.controls.clear();
        panel.texts.clear();
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let mut pen = Pen {
            p,
            ctx,
            t: theme,
            s: panel,
            asks: Vec::new(),
            run: None,
            reach: None,
            tip: None,
        };
        pen.frame(body);
        let (asks, run, reach, tip) = (pen.asks, pen.run, pen.reach, pen.tip);
        if self.tip.is_none() {
            self.tip = tip;
        }
        if let Some(on) = run {
            self.automation
                .request(AutomationRequest::Switch { feature: route, on });
        }
        if let Some(tenths) = reach {
            self.automation
                .combat_request(CombatRequest::Reach(ReachAsk::Nav(tenths)));
        }
        for ask in asks {
            self.automation.combat_request(CombatRequest::Nav(ask));
        }
    }
}

impl Pen<'_, '_, '_> {
    fn frame(&mut self, body: Rect) {
        if !self.s.view.in_world {
            self.s.popup = None;
            let r = Rect::new(
                body.x,
                body.y + body.h / 2.0 - self.u(12.0),
                body.w,
                self.u(24.0),
            );
            self.text(
                r,
                pen::TEXT,
                self.t.dim,
                crate::ui::paint::Align::Centre,
                "No character in the world.",
            );
            return;
        }
        self.escape();
        let covered = self.cover();
        self.body(body);
        self.uncover(covered);
        self.popups(body);
    }

    /// Escape outside a box closes the list or the question open.
    fn escape(&mut self) {
        if self.s.typing() || !self.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        if self.s.popup.is_some() {
            self.s.popup = None;
        } else if self.s.naming.is_some() {
            self.s.naming = None;
        } else if self.s.confirm_delete || self.s.confirm_clear {
            self.s.confirm_delete = false;
            self.s.confirm_clear = false;
        } else {
            return;
        }
        self.ctx.input.take_key(vk::ESCAPE);
    }

    /// Opens the list `pop` under `anchor`.
    fn open(&mut self, pop: Pop, anchor: Rect) {
        self.s.popup = Some((pop, anchor));
        self.s.popup_scroll = 0.0;
    }

    /// Where a new step goes, by the choice and the selection.
    fn at(&self) -> NavAt {
        match (self.s.insert, self.s.current()) {
            (Insert::After, Some(id)) => NavAt::After(id),
            (Insert::Before, Some(id)) => NavAt::Before(id),
            _ => NavAt::End,
        }
    }

    /// Asks for `r`.
    fn ask(&mut self, r: NavRequest) {
        self.asks.push(r);
    }
}
