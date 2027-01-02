//! Panels popped out of the game's window into windows of their own, on the desktop or a second
//! monitor: which panels can be, each popped-out window's own input, what it shows, and what
//! passes between the windows. The window system's half is the window host's; the front end
//! ([`crate::runtime`]) carries between the two.
//!
//! Every panel is docked until the player pops it out with the pip on its title bar. A popped-out
//! panel stays open: it is drawn on its own window instead of the game's, in the frame it has
//! there, takes the pointer there and none here, and goes back where it stood in the game's window
//! when the Dock pip that stands there in its Pop Out pip's place is pressed. Its close button
//! closes it, and opened again it is in its own window, where that stood. What it asks of the game
//! goes the way a docked panel's does. Which panels were out, and where, is kept for each
//! character ([`saved`]).
//!
//! A question to the player stands in the middle of the game's window, which a popped-out window
//! can lie over. It is drawn on every popped-out window over its place too ([`Panes::cover`]),
//! and the pointer there is the game window's ([`Panes::lend`]), so no window hides one.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use pyreal_client_contract::window::PopoutEvent;

use super::{item_tip, pack_names, pad_items, sort, WindowId, Windows};
use crate::art::Art;
use crate::draw::{DrawList, Rect};
use crate::ui::game::{GameState, Item};
use crate::ui::input::{vk, InputFrame, Question};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::Painter;
use crate::ui::{colours::Colours, surface, Drag, HorizonUi, Outcome, Screen};

pub mod saved;

/// Where a pointer that is not over a popped-out window stands.
const NOWHERE: (f32, f32) = (-1.0e6, -1.0e6);

/// How far a pointer holding a popped-out window's title bar goes, in layout units, before the
/// window is moved with it: a press that stays put is a click, on the close button among others.
const HOLD: f32 = 4.0;

/// How far in from a question's edges, in the game window's units, its ground on a popped-out
/// window starts: inside its frame's rounded corners.
const GROUND: f32 = 6.0;

/// The name panel `id` is kept by, if it is one that can be popped out. Every window of the
/// client's own is but the HUD Layout, which arranges the game's window; a plugin's windows are
/// their plugin's.
#[must_use]
pub const fn kept_name(id: WindowId) -> Option<&'static str> {
    Some(match id {
        WindowId::Character => "character",
        WindowId::Inventory => "inventory",
        WindowId::Actions => "spellbook",
        WindowId::Social => "social",
        WindowId::Allegiance => "allegiance",
        WindowId::Map => "map",
        WindowId::Options => "settings",
        WindowId::Examine => "examine",
        WindowId::Loot => "loot",
        WindowId::Vendor => "shop",
        WindowId::Trade => "trade",
        WindowId::Journal => "journal",
        WindowId::Book => "book",
        WindowId::Salvage => "salvage",
        WindowId::Maintenance => "housing",
        WindowId::House => "house",
        WindowId::GameCenter => "chess",
        WindowId::Barber => "barber",
        WindowId::SpellInfo => "spell",
        WindowId::Vitae => "vitae",
        WindowId::Burden => "burden",
        WindowId::Admin => "admin",
        WindowId::BugReport => "bug-report",
        WindowId::LootSorting => "loot-sorting",
        WindowId::FilterItems => "filter-items",
        WindowId::Enlightenment => "enlightenment",
        WindowId::Augmentations => "augmentations",
        WindowId::AwayReport => "away-report",
        WindowId::PlayerShop => "player-shop",
        WindowId::Monsters => "monsters",
        WindowId::Navigation => "navigation",
        WindowId::DungeonMap => "dungeon-map",
        WindowId::DungeonAtlas => "dungeon-atlas",
        WindowId::Items => "items",
        WindowId::LootEditor => "loot-editor",
        WindowId::RynthSettings => "rynth-settings",
        WindowId::Scribe => "scribe",
        WindowId::CommandButtons => "command-buttons",
        WindowId::TimedCommands => "timed-commands",
        WindowId::ActiveGear => "active-gear",
        WindowId::DirtyFighting => "dirty-fighting",
        WindowId::Camp => "camp",
        WindowId::Crafting => "crafting",
        WindowId::TradeShop => "trade-shop",
        WindowId::RynthSort => "rynth-sort",
        WindowId::RynthVision => "rynth-vision",
        WindowId::RynthOracle => "rynth-oracle",
        WindowId::QuestTimers => "quest-timers",
        WindowId::VoidTimers => "void-timers",
        WindowId::FindFeature => "find-feature",
        WindowId::GlobalInventory => "global-inventory",
        WindowId::Translate => "translate",
        WindowId::Meta => "meta",
        WindowId::MetaRule => "meta-rule",
        WindowId::Lua => "lua",
        WindowId::DreamWeave => "dreamweave",
        WindowId::Server => "server",
        WindowId::RynthAi => "rynthai",
        WindowId::Layout | WindowId::Plugin(_) => return None,
    })
}

/// Whether a panel left open in its own window is opened again with the character: one the player
/// opens at any time, not one the game opens on something that will be gone by then.
pub(super) const fn reopens(id: WindowId) -> bool {
    matches!(
        id,
        WindowId::Character
            | WindowId::Inventory
            | WindowId::Actions
            | WindowId::Social
            | WindowId::Allegiance
            | WindowId::Map
            | WindowId::Options
            | WindowId::Journal
            | WindowId::House
            | WindowId::Admin
            | WindowId::LootSorting
            | WindowId::Enlightenment
            | WindowId::Augmentations
            | WindowId::Monsters
            | WindowId::Navigation
            | WindowId::DungeonMap
            | WindowId::DungeonAtlas
            | WindowId::Items
            | WindowId::LootEditor
            | WindowId::RynthSettings
            | WindowId::Scribe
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
            | WindowId::FindFeature
            | WindowId::GlobalInventory
            | WindowId::Translate
            | WindowId::Meta
            | WindowId::Lua
            | WindowId::RynthAi
    )
}

/// The name the window host knows popped-out panel `id`'s window by.
#[must_use]
pub fn host_id(id: WindowId) -> Option<u32> {
    kept_name(id)?;
    WindowId::ALL
        .iter()
        .position(|w| *w == id)
        .and_then(|n| u32::try_from(n).ok())
}

/// The panel the window host's `n` is.
#[must_use]
pub fn panel_of(n: u32) -> Option<WindowId> {
    let id = *WindowId::ALL.get(usize::try_from(n).ok()?)?;
    kept_name(id).map(|_| id)
}

/// What one window's pointer keeps to itself: what it rests on, and the boxes opened on its
/// panel. The game window's are [`Windows`]' own; each popped-out window's are swapped in while
/// it is drawn.
#[derive(Debug, Default)]
struct Over {
    item_hover: Option<item_tip::Hover>,
    hover_rest: Option<crate::ui::appraisals::Resting>,
    item_details: Vec<item_tip::DetailPanel>,
    item_menu: Option<pad_items::ItemMenu>,
    sort_menu: Option<sort::SortMenu>,
    rename_box: Option<pack_names::RenameBox>,
    split_box: Option<(Item, u32)>,
    pad_box: Option<Rect>,
    menu_selection: Option<pyreal_primitives::ObjectId>,
    tip: Option<(String, Vec<String>)>,
}

impl Windows {
    /// Whether panel `id` is one the player can pop out here.
    #[must_use]
    pub fn can_pop_out(&self, id: WindowId) -> bool {
        self.popouts_offered && kept_name(id).is_some()
    }

    /// Whether panel `id` is out in a window of its own, so the game's window neither draws it
    /// nor gives it the pointer or Escape.
    #[must_use]
    pub fn is_popped(&self, id: WindowId) -> bool {
        self.can_pop_out(id) && self.popped.contains(&id)
    }

    /// Pop panel `id` out into a window of its own, where the player can.
    pub fn pop_out(&mut self, id: WindowId) {
        if self.can_pop_out(id) {
            self.popped.insert(id);
            let mut s = self.state(id);
            s.grab = None;
            self.set_state(id, s);
        }
    }

    /// Put panel `id` back in the game's window, over the others.
    pub fn dock(&mut self, id: WindowId) {
        if self.popped.remove(&id) {
            self.order.retain(|w| *w != id);
            self.order.push(id);
        }
    }

    /// The open panels that are out in windows of their own.
    #[must_use]
    pub fn popped_open(&self) -> Vec<WindowId> {
        self.popped
            .iter()
            .copied()
            .filter(|id| {
                self.is_popped(*id) && self.is_open(*id) && !self.retail_hidden.contains(id)
            })
            .collect()
    }

    /// The panels out in windows of their own, in [`WindowId::ALL`]'s order, and whether each is
    /// open.
    #[must_use]
    pub fn popped_list(&self) -> Vec<(WindowId, bool)> {
        WindowId::ALL
            .iter()
            .copied()
            .filter(|id| self.is_popped(*id))
            .map(|id| (id, self.is_open(id) && !self.retail_hidden.contains(&id)))
            .collect()
    }

    /// Put every panel out in a window of its own back in the game's window.
    pub fn dock_all(&mut self) {
        for (id, _) in self.popped_list() {
            self.dock(id);
        }
    }

    /// Keep which panels of the character `name` on the server at `address` are out in windows
    /// of their own, under `dir`: taken up when the character is new here, then noted as they
    /// stand at `now`. Only for a host that offers such windows. With nothing kept every panel
    /// is docked.
    pub fn follow_popouts(&mut self, dir: Option<&Path>, address: &str, name: &str, now: f64) {
        if name.is_empty() {
            return;
        }
        if self.popout_saved.load_for(dir, address, name) {
            self.popped.clear();
            self.popout_places.clear();
            for id in WindowId::ALL {
                let Some(key) = kept_name(id) else {
                    continue;
                };
                let kept = self.popout_saved.get(key);
                if let Some(at) = kept.at {
                    self.popout_places.insert(id, at);
                }
                if kept.out {
                    self.popped.insert(id);
                    if kept.open && reopens(id) {
                        self.pending.push(id);
                    }
                }
            }
            return;
        }
        for id in WindowId::ALL {
            let Some(key) = kept_name(id) else {
                continue;
            };
            // Still waiting to be opened: what is kept of it stands.
            if self.pending.contains(&id) {
                continue;
            }
            let kept = saved::Kept {
                out: self.popped.contains(&id),
                open: self.is_open(id) && !self.is_shop_bag(id),
                at: self.popout_places.get(&id).copied(),
            };
            self.popout_saved.note(key, kept);
        }
        self.popout_saved.write(now);
    }

    /// Write what is kept of the popped-out panels, as the interface is let go of.
    pub fn keep_popouts_now(&mut self) {
        self.popout_saved.write_now();
    }

    /// The size of popped-out panel `id`'s window, in the pixels `p` draws the game's window in:
    /// its window as it stands there, title bar and all.
    fn popped_size(&self, p: &Painter<'_>, id: WindowId) -> (u32, u32) {
        let ((mut w, mut h), _) = self.geometry_of(id);
        // The dashboard's open menu or list, which no window but its own can show, fits in it.
        if id == WindowId::RynthAi {
            if let Some((right, bottom)) = self.rynthai.popped_reach {
                w = w.max(right);
                h = h.max(bottom);
            }
        }
        let k = p.scale;
        let wide = w * k;
        let tall = h * k;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a panel's size in pixels, positive and small.
        let size = (wide.round().max(1.0) as u32, tall.round().max(1.0) as u32);
        size
    }

    fn swap_over(&mut self, over: &mut Over) {
        std::mem::swap(&mut self.item_hover, &mut over.item_hover);
        std::mem::swap(&mut self.hover_rest, &mut over.hover_rest);
        std::mem::swap(&mut self.item_details, &mut over.item_details);
        std::mem::swap(&mut self.item_menu, &mut over.item_menu);
        std::mem::swap(&mut self.sort_menu, &mut over.sort_menu);
        std::mem::swap(&mut self.rename_box, &mut over.rename_box);
        std::mem::swap(&mut self.split_box, &mut over.split_box);
        std::mem::swap(&mut self.pad_box, &mut over.pad_box);
        std::mem::swap(&mut self.menu_selection, &mut over.menu_selection);
        std::mem::swap(&mut self.tip, &mut over.tip);
    }

    /// Popped-out panel `id` on its own window, which is the painter's whole screen: the frame it
    /// has in the game's window with a Dock pip for its Pop Out pip, its contents, and over them
    /// what a panel opens on itself. Its close button closes the panel, which stays popped out. `typing` when one of
    /// its text boxes had the keyboard as it was last drawn; `held` where the pointer took hold of
    /// the title bar. Whether the window is now to be moved with the pointer.
    #[allow(clippy::too_many_arguments)]
    fn popped_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        id: WindowId,
        typing: bool,
        held: &mut Option<(f32, f32)>,
        out: &mut Outcome,
    ) -> bool {
        let k = p.scale;
        let all = Rect::new(0.0, 0.0, p.screen.0, p.screen.1);
        self.tip = None;
        self.tip_colours.clear();
        self.begin_item_hover();
        self.press_at = (ctx.input.pressed[0] || ctx.input.pressed[1]).then_some(ctx.input.mouse);
        let selected = state.target.as_ref().map(|t| t.id);
        if selected != self.menu_selection {
            self.menu_selection = selected;
            self.item_menu = None;
            self.sort_menu = None;
        }
        // Escape in this window is its own: what is open on the panel closes first, then the page
        // it rests on, then the panel, unless a list, menu, question or text box in it takes the
        // key itself, as in the game's window.
        let capturing = typing || self.escape_held(state) || self.keeps_escape(id);
        if !capturing && ctx.input.take_key(vk::ESCAPE) {
            if self.menu_open() {
                self.close_menus();
            } else if !self.leave_page(id) {
                self.close(id);
            }
        }
        p.surface();
        ctx.input.surface = surface::window(id, 0);
        ctx.input.occluders.clear();
        ctx.input.occluders.extend(self.pad_box);
        // The frame it has in the game's window, filling a desktop window that has none of the
        // system's.
        self.size_popped(id, p, ctx);
        let ((w, _), _) = self.geometry_of(id);
        let title = Self::window_title(p, state, id, w * k).to_string();
        let mut frame = kit::WindowState {
            open: true,
            pos: Some((0.0, 0.0)),
            // Open long since: the desktop's window is not faded in.
            opened_at: ctx.time - 1.0,
            pop_out: true,
            popped: true,
            ..kit::WindowState::default()
        };
        // A RynthSuite window's theme and size, for its frame.
        let flat = super::rynthai::flat_glyph(id).map(|glyph| {
            let theme = pyreal_rynthai_panel::theme::Theme::of(
                ctx,
                self.options_page.rynth_colours.custom(),
            );
            let size = if super::rynthai::follows_size(id) {
                self.rynthai.state.prefs.size
            } else {
                100
            };
            (glyph, theme, size)
        });
        let dash = id == WindowId::RynthAi;
        let win = match flat {
            // The dashboard stands bare, on a ground of its own colour that fills the window:
            // it is held by its header, docked by its Dock chip and closed by its X
            // ([`Windows::rynthai_window`]).
            None if dash => {
                let theme = pyreal_rynthai_panel::theme::Theme::of(
                    ctx,
                    self.options_page.rynth_colours.custom(),
                );
                let size = self.rynthai.state.prefs.size;
                let mut ui = pyreal_rynthai_panel::ui::Ui::with_theme(p, ctx, size, theme);
                pyreal_rynthai_panel::flat::ground(&mut ui, all, 1.0);
                let _ = ui.finish();
                ctx.input
                    .nav
                    .layer(all, "RynthAi", pyreal_ui_kit::nav::PanelKind::Window);
                kit::WindowOut {
                    body: all,
                    rect: all,
                    closed: false,
                    minimize: false,
                    pop_out: false,
                    pop_out_at: None,
                    title_doubled: false,
                }
            }
            Some((glyph, theme, size)) => {
                let look = pyreal_rynthai_panel::flat::Frame {
                    title: &title,
                    glyph,
                    opacity: 1.0,
                    size,
                };
                pyreal_rynthai_panel::flat::window(
                    p,
                    ctx,
                    &mut frame,
                    theme,
                    look,
                    (all.w / k, all.h / k),
                    (0.0, 0.0),
                )
            }
            None => kit::window(
                p,
                ctx,
                &mut frame,
                &title,
                (all.w / k, all.h / k),
                (0.0, 0.0),
            ),
        };
        if win.title_doubled {
            self.sizes.own(id);
        }
        ctx.input.nav.rename(id.title());
        self.whole_window_drop(ctx, state, id, win.rect);
        let first = p.list.mark();
        self.window_body(p, ctx, state, id, win.body, out);
        self.sizes.drawn(id, &mut p.list.quads[first..]);
        self.size_marks(id, p, ctx, win.rect, true);
        if let Some(pip) = win.pop_out_at {
            self.popout_buttons.insert(id, pip);
            if ctx.input.hover(&pip) {
                self.tip = Some(("Dock".to_owned(), Vec::new()));
            }
        }
        if win.pop_out {
            self.dock(id);
        }
        ctx.input.occluders.clear();
        ctx.input.surface = surface::OVER_WINDOWS;
        self.item_boxes(p, ctx, state, out);
        if !self.draw_hover_details(p, ctx, state, out) {
            if let Some((title, lines)) = &self.tip {
                ctx.input.tip = None;
                kit::tooltip_coloured(p, ctx, title, lines, self.tip_line_colours());
            }
        }
        kit::asked_tooltip(p, ctx);
        if win.closed {
            self.close(id);
        }
        if dash {
            // What its open menu or list reaches to, for the window's size.
            self.rynthai.popped_reach = self
                .rynthai
                .state
                .popup_rect
                .map(|r| (r.right() / k, r.bottom() / k));
        }
        if frame.grab.is_some() || std::mem::take(&mut self.rynthai.popped_hold) {
            *held = Some(ctx.input.mouse);
        }
        if !ctx.input.down[0] {
            *held = None;
        }
        let moved = held.is_some_and(|from| {
            let (x, y) = (ctx.input.mouse.0 - from.0, ctx.input.mouse.1 - from.1);
            x * x + y * y > (HOLD * k) * (HOLD * k)
        });
        if moved {
            *held = None;
        }
        moved
    }
}

impl HorizonUi {
    /// What the player, or the window system, did to the popped-out window the host knows as `n`,
    /// at `time_ms`. One closed closes its panel, which stays popped out; one the system would
    /// not make puts its panel back in the game's window.
    pub fn popout_heard(&mut self, n: u32, event: PopoutEvent, time_ms: u32) {
        let Some(id) = panel_of(n) else {
            return;
        };
        if event == PopoutEvent::Refused {
            self.windows.dock(id);
            return;
        }
        if matches!(
            event,
            PopoutEvent::Focused | PopoutEvent::Button { pressed: true, .. }
        ) {
            self.panes.raise(id);
        }
        let close = match self.panes.by_id.get_mut(&id) {
            Some(pane) => pane.event(event, time_ms),
            None => event == PopoutEvent::CloseRequested,
        };
        if close {
            self.windows.close(id);
        }
    }

    /// The panels to be shown in windows of their own now: in the world only.
    #[must_use]
    pub fn popped_out(&self) -> Vec<WindowId> {
        if self.screen == Screen::Game {
            self.windows.popped_open()
        } else {
            Vec::new()
        }
    }

    /// Whether a text box has the keyboard, in the game's window or a popped-out one.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.text_focus || self.panes.typing()
    }
}

/// One popped-out window as the window host had it before the frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Host {
    /// Its client size, in pixels.
    pub size: (u32, u32),
    /// Its pixels to one unit of the game's window.
    pub pixels_per_unit: f64,
    /// Its client area's corner on the desktop, in pixels.
    pub origin: Option<(i32, i32)>,
    /// The left and right edges of the screen it stands on, in the desktop's pixels.
    pub screen: Option<(i32, i32)>,
    /// Whether it always stands in front of the game's window.
    pub in_front: bool,
}

/// One popped-out window's own share of the interface: its input, its picture's list and what
/// is wanted of its window.
#[derive(Debug)]
pub struct Pane {
    pub input: InputFrame,
    pub list: DrawList,
    /// Its window's title, and the size wanted of it in the game window's pixels.
    pub title: String,
    pub size: (u32, u32),
    /// Its window as the host has it, once it has one.
    pub host: Option<Host>,
    /// Whether its window is the active one.
    pub focused: bool,
    /// Whether one of its text boxes had the keyboard when it was last drawn.
    pub typing: bool,
    /// Whether its Navigation step list had the keyboard when it was last drawn.
    pub step_list: bool,
    /// Its text box is to let the keyboard go, the window having stopped being the active one.
    blur: bool,
    /// What is in hand in this window.
    pub drag: Option<Drag>,
    /// The player took hold of its title bar and pulled, in the frame last drawn.
    pub moving: bool,
    /// How far its window is to move, in its pixels: [`PopoutRequest::shift`].
    ///
    /// [`PopoutRequest::shift`]: pyreal_client_contract::window::PopoutRequest::shift
    pub shift: (i32, i32),
    /// Where the pointer took hold of its title bar, while it has not yet pulled.
    held: Option<(f32, f32)>,
    /// Where it shows the paper doll, and how many quads of its list are under it.
    pub doll: Option<(Rect, usize)>,
    /// Where a drag could land in it as last drawn.
    pub drops: Vec<(Rect, Option<kit::Drop>)>,
    /// Its own pointer and buttons, while the game's window has them for a question over it.
    lent: Option<((f32, f32), [bool; 3])>,
    /// The press held down began on a question over it.
    lending: bool,
    over: Over,
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            input: InputFrame {
                mouse: NOWHERE,
                ..InputFrame::default()
            },
            list: DrawList::default(),
            title: String::new(),
            size: (0, 0),
            host: None,
            focused: false,
            typing: false,
            step_list: false,
            blur: false,
            drag: None,
            moving: false,
            shift: (0, 0),
            held: None,
            doll: None,
            drops: Vec::new(),
            lent: None,
            lending: false,
            over: Over::default(),
        }
    }
}

impl Pane {
    /// What the player did to the window, at `time_ms`, into the next frame's input. `true` when
    /// the window system asked for it to close.
    pub fn event(&mut self, event: PopoutEvent, time_ms: u32) -> bool {
        let f = &mut self.input;
        match event {
            PopoutEvent::CloseRequested => return true,
            // The front end's to hear: the panel goes back into the game's window.
            PopoutEvent::Refused => {}
            PopoutEvent::PointerMoved { x, y } => {
                #[allow(clippy::cast_possible_truncation)]
                // LINT-OK: a point in a window, a few thousand pixels at most.
                {
                    f.mouse = (x as f32, y as f32);
                }
            }
            // A button held keeps the pointer where it was last, for the drag.
            PopoutEvent::PointerLeft => {
                if !f.down.contains(&true) {
                    f.mouse = NOWHERE;
                }
            }
            PopoutEvent::Button { button, pressed } => {
                let i = usize::from(button.min(2));
                f.down[i] = pressed;
                if pressed {
                    f.pressed[i] = true;
                    if i == 0 {
                        f.note_left_press(time_ms);
                    }
                } else {
                    f.released[i] = true;
                }
            }
            PopoutEvent::Wheel { notches } => f.wheel += notches,
            PopoutEvent::Focused => {
                self.focused = true;
                self.blur = false;
            }
            PopoutEvent::Unfocused => {
                self.focused = false;
                self.blur = self.typing;
                self.typing = false;
                for i in 0..3 {
                    if f.down[i] {
                        f.down[i] = false;
                        f.released[i] = true;
                    }
                }
            }
        }
        false
    }

    /// The pointer lent for a question is this window's again.
    fn give_back(&mut self) {
        if let Some((mouse, down)) = self.lent.take() {
            self.input.mouse = mouse;
            self.input.down = down;
        }
    }

    /// Where `at`, a point of this window, is on the desktop.
    fn on_desktop(&self, at: (f32, f32)) -> Option<(f32, f32)> {
        on_desktop(self.host?.origin?, at)
    }

    /// Where the game window's corner is in this window, and its pixels to one of that window's
    /// units.
    fn of_game(&self, game: (i32, i32)) -> Option<((f32, f32), f32)> {
        let host = self.host.filter(|h| h.size.0 > 0 && h.size.1 > 0)?;
        let origin = host.origin?;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        // LINT-OK: a desktop's pixels, and a ratio of two monitors' scales.
        Some((
            (
                game.0.saturating_sub(origin.0) as f32,
                game.1.saturating_sub(origin.1) as f32,
            ),
            host.pixels_per_unit as f32,
        ))
    }

    /// The point of the game's window the pointer is over, where one of its `questions` stands.
    fn on_question(&self, game: Option<(i32, i32)>, questions: &[Question]) -> Option<(f32, f32)> {
        let ((x, y), scale) = self.of_game(game?)?;
        if self.input.mouse == NOWHERE || scale <= 0.0 {
            return None;
        }
        let (mx, my) = self.input.mouse;
        let at = ((mx - x) / scale, (my - y) / scale);
        questions
            .iter()
            .any(|q| q.rect.contains(at.0, at.1))
            .then_some(at)
    }

    /// Draw `questions`, drawn on the game's window in `game`, over this window where it lies
    /// over them.
    fn cover(&mut self, origin: (i32, i32), game: &DrawList, questions: &[Question]) {
        let Some(((x, y), scale)) = self.of_game(origin) else {
            return;
        };
        let here = |r: Rect| Rect::new(x + r.x * scale, y + r.y * scale, r.w * scale, r.h * scale);
        #[allow(clippy::cast_precision_loss)] // a window's pixels
        let all = self
            .host
            .map(|h| Rect::new(0.0, 0.0, h.size.0 as f32, h.size.1 as f32))
            .unwrap_or_default();
        for q in questions {
            if q.modal {
                self.list.fill(all, crate::ui::pregame::MODAL_DIM);
            }
            let rect = here(q.rect);
            if rect.intersect(&all).is_none() {
                continue;
            }
            // The box lets what is under it through, which here is this window's words.
            self.list.fill(rect.inset(GROUND * scale), 0xFF00_0000);
            let quads = game.quads.get(q.quads.clone()).unwrap_or_default();
            self.list.quads.extend(quads.iter().map(|quad| {
                let mut quad = *quad;
                quad.dst = here(quad.dst);
                quad.clip = quad.clip.map(here);
                quad
            }));
        }
    }

    /// The point of this window desktop point `at` is on, if it is on it.
    fn under(&self, at: (f32, f32)) -> Option<(f32, f32)> {
        let host = self.host?;
        within(host.origin?, host.size, at)
    }
}

#[allow(clippy::cast_precision_loss)] // a desktop's pixels
fn on_desktop(origin: (i32, i32), at: (f32, f32)) -> Option<(f32, f32)> {
    Some((origin.0 as f32 + at.0, origin.1 as f32 + at.1))
}

/// Desktop point `at` in the window `size` big whose corner is at `origin`, if it is inside it.
#[allow(clippy::cast_precision_loss)] // a desktop's pixels
fn within(origin: (i32, i32), size: (u32, u32), at: (f32, f32)) -> Option<(f32, f32)> {
    let local = (at.0 - origin.0 as f32, at.1 - origin.1 as f32);
    (local.0 >= 0.0 && local.1 >= 0.0 && local.0 < size.0 as f32 && local.1 < size.1 as f32)
        .then_some(local)
}

/// A window of the client's: the game's, or a popped-out panel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Game,
    Pane(WindowId),
}

/// What is dragged over a window it was not picked up in, drawn there too.
#[derive(Debug)]
pub struct Ghost {
    over: At,
    at: (f32, f32),
    drag: Drag,
}

/// The popped-out windows' shares of the interface.
#[derive(Debug, Default)]
pub struct Panes {
    /// By the panel, while it is out.
    pub by_id: BTreeMap<WindowId, Pane>,
    /// The game window's client area's corner on the desktop, in pixels.
    pub game_origin: Option<(i32, i32)>,
    /// The windows that were made or became the active one, the latest last: the one on top.
    raised: Vec<WindowId>,
    /// The windows of scripts out on the desktop, by the window host's number: only what the
    /// game's questions over them need.
    pub scripts: BTreeMap<u32, Pane>,
    /// A question was up when the frame was last drawn, and whether it takes every key.
    asked: Option<bool>,
}

impl Panes {
    /// Panel `id`'s window is on top of the other popped-out ones.
    fn raise(&mut self, id: WindowId) {
        self.raised.retain(|r| *r != id);
        self.raised.push(id);
    }

    /// The popped-out window on top at desktop point `at`, and the point of it that is.
    fn on_top_at(&self, at: (f32, f32)) -> Option<(WindowId, (f32, f32))> {
        self.raised
            .iter()
            .rev()
            .find_map(|id| Some((*id, self.by_id.get(id)?.under(at)?)))
    }

    /// The popped-out window the key going down, a virtual key with Ctrl held or not, is for:
    /// the active one while one of its text boxes has the keyboard, for its step list's own keys
    /// while the list has it, and for Escape. Any other key is the game's, wherever it is typed,
    /// and so is Escape while a question is up, which it answers.
    pub fn takes_key(&mut self, virtual_key: usize, ctrl: bool) -> Option<&mut Pane> {
        if self.asked == Some(true) {
            return None;
        }
        let step_key = super::navigation::step_list_key(virtual_key, ctrl);
        let escape = virtual_key == vk::ESCAPE && self.asked.is_none();
        self.by_id
            .values_mut()
            .find(|p| p.focused)
            .filter(|p| p.typing || (p.step_list && step_key) || escape)
    }

    /// The active popped-out window, while one of its text boxes has the keyboard.
    pub fn typing_pane(&mut self) -> Option<&mut Pane> {
        self.by_id.values_mut().find(|p| p.focused && p.typing)
    }

    /// Whether a text box in a popped-out window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.by_id.values().any(|p| p.focused && p.typing)
    }

    /// Whether something is in hand in a popped-out window.
    #[must_use]
    pub fn dragging(&self) -> bool {
        self.by_id.values().any(|p| p.drag.is_some())
    }

    /// Text copied or cut in a popped-out window since the last call.
    pub fn take_copied(&mut self) -> Option<String> {
        self.by_id.values_mut().find_map(|p| p.input.copied.take())
    }

    /// The panel showing the paper doll, and where.
    #[must_use]
    pub fn doll(&self) -> Option<(WindowId, Rect, usize)> {
        self.by_id
            .iter()
            .find_map(|(id, p)| p.doll.map(|(r, at)| (*id, r, at)))
    }

    /// Give the game's window, before the frame, the pointer of a popped-out window that is over
    /// one of its questions, unless it holds something from elsewhere. A modal question takes the
    /// presses beside it too. What the game's `input` had, to put back after the frame.
    pub fn lend(
        &mut self,
        input: &mut InputFrame,
        drag: Option<&Drag>,
    ) -> Option<((f32, f32), [bool; 3])> {
        let game = self.game_origin;
        let dragging = drag.is_some() || self.dragging();
        let modal = input.questions_last.iter().any(|q| q.modal);
        let mut had = None;
        for pane in self.by_id.values_mut().chain(self.scripts.values_mut()) {
            let at = pane.on_question(game, &input.questions_last);
            let held = pane.input.down[0] && !pane.input.pressed[0] && !pane.lending;
            let Some(at) = at.filter(|_| !dragging && !held && had.is_none()) else {
                pane.lending = false;
                if modal {
                    pane.input.pressed = [false; 3];
                    pane.input.double = false;
                }
                continue;
            };
            had = Some((input.mouse, input.down));
            let own = &mut pane.input;
            pane.lent = Some((own.mouse, own.down));
            pane.lending = own.down[0];
            input.mouse = at;
            input.down = own.down;
            input.pressed = std::mem::take(&mut own.pressed);
            input.released = std::mem::take(&mut own.released);
            input.double = std::mem::take(&mut own.double);
            input.wheel += std::mem::take(&mut own.wheel);
            own.mouse = NOWHERE;
            own.down = [false; 3];
        }
        had
    }

    /// Once the game window's frame is drawn in `game`: its `questions` over every popped-out
    /// window lying over them.
    pub fn cover(&mut self, game: &DrawList, questions: &[Question]) {
        self.asked = (!questions.is_empty()).then(|| questions.iter().any(|q| q.modal));
        for pane in self.scripts.values_mut() {
            pane.list.clear();
            pane.input.next_frame();
            pane.give_back();
        }
        let Some(origin) = self.game_origin.filter(|_| !questions.is_empty()) else {
            return;
        };
        for pane in self.by_id.values_mut().chain(self.scripts.values_mut()) {
            pane.cover(origin, game, questions);
        }
    }

    /// What the player did to script window `n` at `time_ms`, as the script is to hear it: what
    /// is done on one of the game's `questions` over it, or beside a modal one, is the question's.
    pub fn script_heard(
        &mut self,
        n: u32,
        event: PopoutEvent,
        time_ms: u32,
        questions: &[Question],
    ) -> Option<PopoutEvent> {
        let game = self.game_origin;
        let pane = self.scripts.entry(n).or_default();
        pane.event(event, time_ms);
        let over = pane.on_question(game, questions).is_some() || questions.iter().any(|q| q.modal);
        match event {
            PopoutEvent::PointerMoved { .. } if over => Some(PopoutEvent::PointerLeft),
            // A button let go is always heard: the press may have been the script's.
            PopoutEvent::Button { pressed: true, .. } | PopoutEvent::Wheel { .. } if over => None,
            _ => Some(event),
        }
    }

    /// Carry what is in hand between the windows, before the frame draws any: let go over
    /// another window of the client's, it is that window's to land, with the pointer where it is
    /// there; held over one, it is drawn there too ([`Ghost`]). The game window, `screen` big,
    /// has `input` and holds `drag`.
    pub fn carry(
        &mut self,
        input: &mut InputFrame,
        drag: &mut Option<Drag>,
        screen: (f32, f32),
    ) -> Option<Ghost> {
        let from = if drag.as_ref().is_some_and(|d| d.active) {
            At::Game
        } else {
            At::Pane(
                *self
                    .by_id
                    .iter()
                    .find(|(_, p)| p.drag.as_ref().is_some_and(|d| d.active))?
                    .0,
            )
        };
        let (mouse, held) = match from {
            At::Game => (input.mouse, input.down[0]),
            At::Pane(id) => {
                let p = self.by_id.get(&id)?;
                (p.input.mouse, p.input.down[0])
            }
        };
        let at = match from {
            At::Game => on_desktop(self.game_origin?, mouse)?,
            At::Pane(id) => self.by_id.get(&id)?.on_desktop(mouse)?,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a window's size in whole pixels.
        let game_size = (screen.0.max(0.0) as u32, screen.1.max(0.0) as u32);
        let in_game = self
            .game_origin
            .and_then(|o| within(o, game_size, at))
            .map(|l| (At::Game, l));
        // The press that began a drag in the game's window put it on top of every window that
        // does not always stand in front of it.
        let covers = |id: &WindowId| {
            from != At::Game || in_game.is_none() || self.by_id[id].host.is_some_and(|h| h.in_front)
        };
        let (over, local) = self
            .on_top_at(at)
            .filter(|(id, _)| covers(id))
            .map(|(id, l)| (At::Pane(id), l))
            .or(in_game)?;
        // Over the window it was picked up in, it is that window's.
        if over == from {
            return None;
        }
        if held {
            let drag = match from {
                At::Game => drag.clone(),
                At::Pane(id) => self.by_id.get(&id)?.drag.clone(),
            }?;
            return Some(Ghost {
                over,
                at: local,
                drag,
            });
        }
        let carried = match from {
            At::Game => drag.take(),
            At::Pane(id) => self.by_id.get_mut(&id)?.drag.take(),
        };
        match over {
            At::Game => {
                *drag = carried;
                input.mouse = local;
                input.down[0] = false;
            }
            At::Pane(id) => {
                let p = self.by_id.get_mut(&id)?;
                p.drag = carried;
                p.input.mouse = local;
                p.input.down[0] = false;
            }
        }
        None
    }
}

impl Ghost {
    /// Whether it is over a popped-out window, whatever of the game's is behind that.
    #[must_use]
    pub fn over_popped_out(&self) -> bool {
        self.over != At::Game
    }

    /// What is dragged over the game's window from a popped-out one, drawn on `p`.
    pub fn draw_on_game(&self, p: &mut Painter<'_>) {
        if self.over == At::Game {
            self.draw(p);
        }
    }

    fn draw(&self, p: &mut Painter<'_>) {
        if let Some(icon) = crate::ui::drag_picture(p, &self.drag) {
            crate::ui::draw_lifted(p, &icon, self.at);
        }
    }
}

/// What the popped-out windows are drawn with, as the game window's frame has it.
#[derive(Debug)]
pub struct Frame<'a> {
    pub time: f64,
    pub dt: f64,
    pub art: &'a Arc<Art>,
    pub colours: &'a Colours,
    pub airborne: bool,
    pub pad_family: pyreal_input::pad::PadFamily,
    /// A box of the game window's holds the player's presses and keys.
    pub held: bool,
    /// Shift, Control and Alt as the game window's input has them, whichever window is active.
    pub modifiers: (bool, bool, bool),
    pub ghost: Option<&'a Ghost>,
}

/// Draw each popped-out panel for its window, from the state of the game, in the game window's
/// frame, whose painter is `game`: what they ask joins `out`.
pub fn draw(
    panes: &mut Panes,
    windows: &mut Windows,
    game: &Painter<'_>,
    frame: &Frame<'_>,
    state: &GameState,
    out: &mut Outcome,
) {
    let wanted = windows.popped_open();
    panes.by_id.retain(|id, _| wanted.contains(id));
    panes.raised.retain(|id| wanted.contains(id));
    for id in wanted {
        if !panes.raised.contains(&id) {
            panes.raise(id);
        }
        let pane = panes.by_id.entry(id).or_default();
        pane.size = windows.popped_size(game, id);
        let width = id.geometry().0 .0 * game.scale;
        pane.title = format!("{} - Pyreal", Windows::window_title(game, state, id, width));
        pane.list.clear();
        pane.doll = None;
        pane.moving = false;
        pane.shift = (0, 0);
        let Some(host) = pane.host.filter(|h| h.size.0 > 0 && h.size.1 > 0) else {
            continue;
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        // LINT-OK: a ratio of two monitors' scales, and window pixels.
        let (scale, screen) = (
            game.scale * host.pixels_per_unit as f32,
            (host.size.0 as f32, host.size.1 as f32),
        );
        (pane.input.shift, pane.input.ctrl, pane.input.alt) = frame.modifiers;
        if std::mem::take(&mut pane.blur) {
            // A press nowhere: the box that had the keyboard lets it go, as it does for any
            // press outside it.
            pane.input.mouse = NOWHERE;
            pane.input.pressed[0] = true;
        }
        if frame.held {
            pane.input.pressed = [false; 3];
            pane.input.keys.clear();
            pane.input.chars.clear();
            pane.input.wheel = 0.0;
        }
        let mut paint = Painter {
            list: &mut pane.list,
            art: frame.art,
            scale,
            screen,
            fade: 1.0,
        };
        let all = Rect::new(0.0, 0.0, screen.0, screen.1);
        let mut ctx = Ctx {
            kit: pyreal_ui_kit::widgets::Ctx {
                time: frame.time,
                dt: frame.dt,
                input: &mut pane.input,
                colours: frame.colours,
                // The whole window is the interface's: nothing dropped in it falls to the
                // world.
                hot: true,
            },
            drag: &mut pane.drag,
            drops: vec![(all, None)],
            magic: Vec::new(),
            airborne: frame.airborne,
            pad_family: frame.pad_family,
        };
        if id == WindowId::RynthAi {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: places on the desktop.
            let screen = host
                .origin
                .zip(host.screen)
                .map(|((x, _), (from, to))| ((from - x) as f32, (to - x) as f32));
            windows.rynthai.popped_screen = screen;
        }
        let mut doll = windows.doll.take();
        windows.swap_over(&mut pane.over);
        // The mule's body is the game window's to draw.
        windows.dreamweave.mule_popped = id == WindowId::DreamWeave;
        pane.moving = windows.popped_window(
            &mut paint,
            &mut ctx,
            state,
            id,
            pane.typing,
            &mut pane.held,
            out,
        );
        windows.dreamweave.mule_popped = false;
        if id == WindowId::RynthAi {
            let shift = std::mem::take(&mut windows.rynthai.popped_shift);
            pane.shift = (pyreal_primitives::num::to_i32(shift.round()), 0);
        }
        if let Some(ghost) = frame.ghost.filter(|g| g.over == At::Pane(id)) {
            ghost.draw(&mut paint);
        }
        let part = windows.part_of_stack();
        let group = ctx
            .drag
            .as_ref()
            .filter(|d| windows.in_group(d.item))
            .map(|_| windows.picked_items(state))
            .unwrap_or_default();
        crate::ui::drag_step(&mut paint, &mut ctx, (&[], &[]), None, part, &group, out);
        pane.drops = std::mem::take(&mut ctx.drops);
        windows.swap_over(&mut pane.over);
        std::mem::swap(&mut windows.doll, &mut doll);
        pane.doll = doll;
        pane.typing = pane.input.text_focus;
        pane.step_list = id == WindowId::Navigation && windows.navigation.has_keys();
        pane.input.next_frame();
        pane.give_back();
    }
}
