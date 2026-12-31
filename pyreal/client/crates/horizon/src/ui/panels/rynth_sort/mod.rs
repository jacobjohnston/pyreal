//! RynthSort's window: Auto-sort's switch, Sort now, Clean and Put back, each pack as a card with
//! what its rules name and what is in it, what a sort would move next, what is left alone and what
//! happened. An item dragged onto a side pack, or clicked, offers where its kind or its name goes.
//!
//! The sorter fills the [`Screen`] the window draws, and takes what the player asks of it as
//! [`ScreenAsk`]s.

mod cards;
mod pen;
mod plan;
mod sheets;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pyreal_automation::rynth_sort::screen::{Screen, ScreenAsk};
use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::Ui;

use super::automation::AutomationRequest;
use super::lua_window::{drag_corner, draw_corner, whole};
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::{GameState, Item};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::Outcome;

use pen::Pen;

/// The typed boxes' keyboard ids.
const FIND: u32 = 0x0C4C_0001;
const RULE_NAME: u32 = 0x0C4C_0002;
const MULE: u32 = 0x0C4C_0003;
const HANDY_NAME: u32 = 0x0C4C_0004;

/// The smallest the window goes, in RynthAi pixels with its frame.
const LEAST: (f32, f32) = (380.0, 360.0);

/// `size`, or the smallest the window goes.
pub(super) fn at_least(size: (f32, f32)) -> (f32, f32) {
    (size.0.max(LEAST.0), size.1.max(LEAST.1))
}

/// What stands over the packs. A side pack is told by its object id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    /// An item: why it is where it is, and where to send it.
    Item(u32),
    /// An item let go over a side pack: what goes there.
    Drop {
        item: u32,
        pack: u32,
    },
    /// A side pack's job.
    Job(u32),
    /// What else goes to a side pack.
    Rule(u32),
    Layouts,
    /// What is kept at the front of the main pack.
    Handy,
}

/// The window's own state.
#[derive(Debug, Clone, Default)]
pub struct RynthSortWindow {
    pub sheet: Option<Sheet>,
    /// Find an item's words.
    pub find: String,
    /// The sheets' boxes: a part of a name for a rule, the mule, a part of a name for the handy
    /// list.
    pub rule_name: String,
    pub mule: String,
    pub handy_name: String,
    /// The starter layout previewed.
    pub previewed: Option<&'static str>,
    /// The handy list's kinds are open to pick from.
    picking_handy: bool,
    scroll: f32,
    content: f32,
    /// The main pack's slots scroll by themselves: how far, how tall they are and where they show.
    slots_scroll: f32,
    slots: Option<(Rect, f32)>,
    sheet_scroll: f32,
    /// The open sheet's height as last drawn, and where it stood.
    sheet_height: Option<f32>,
    sheet_rect: Option<Rect>,
    toast_rect: Option<Rect>,
    /// Each card's height as last drawn, by its pack.
    heights: BTreeMap<u32, f32>,
    /// The tile pressed, and whether it is being dragged.
    pressed: Option<u32>,
    dragging: bool,
    /// Where the corner being dragged was taken.
    resizing: Option<(f32, f32)>,
    /// The character the layouts were offered to.
    offered: String,
    /// The sorter was asked to fit the layouts.
    fitting: bool,
    /// The controls this frame by name, and the lines drawn, for tests.
    pub controls: Vec<(String, Rect)>,
    pub lines: Vec<String>,
}

impl RynthSortWindow {
    /// Opens `sheet`, from its top.
    pub fn show(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
        self.sheet_scroll = 0.0;
        self.sheet_height = None;
        self.sheet_rect = None;
        self.picking_handy = false;
        self.rule_name.clear();
    }

    /// Escape is the window's own while a sheet is open.
    #[must_use]
    pub const fn takes_escape(&self) -> bool {
        self.sheet.is_some()
    }
}

/// What a frame asks for besides the sorter's asks.
#[derive(Debug, Default)]
struct Asked {
    asks: Vec<ScreenAsk>,
    /// Select this in the game.
    select: Option<u32>,
    /// A tile was pressed: it is in hand.
    lift: Option<u32>,
    /// The gear was pressed.
    settings: bool,
}

impl Windows {
    /// The size the player gives the window by its lower right corner, kept with the dashboard's
    /// settings once it is let go. In layout units, `k` screen pixels each.
    pub(super) fn rynth_sort_resize(
        &mut self,
        ctx: &mut Ctx<'_>,
        frame: &crate::ui::kit::WindowState,
        size: (f32, f32),
        default_pos: (f32, f32),
        k: f32,
    ) -> (f32, f32) {
        let own = self.own_scale(WindowId::RynthSort);
        let at = frame.pos.unwrap_or(default_pos);
        let held = &mut self.rynth_sort.resizing;
        let Some((want, let_go)) = drag_corner(ctx, held, at, size, (k, own), LEAST) else {
            return size;
        };
        self.rynthai.state.prefs.sort = Some(whole(want));
        if let_go {
            self.rynthai.save();
        }
        (want.0 * own, want.1 * own)
    }

    /// The window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn rynth_sort_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
        out: &mut Outcome,
    ) {
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let screen: Arc<Screen> = self.automation.view.sort.clone().unwrap_or_default();
        let items: HashMap<u32, &Item> = state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, inside)| inside))
            .map(|i| (i.id.0, i))
            .collect();
        let in_hand = ctx
            .drag
            .as_ref()
            .filter(|d| d.lands_in_world())
            .map(|d| d.item.0);
        let mut asked = Asked::default();
        self.rynth_sort.follow_press(
            ctx.input.down[0],
            in_hand,
            screen.not_ready.is_none(),
            &mut asked,
        );
        let popped = self.is_popped(WindowId::RynthSort);
        let mut focus = self.typing_field;
        let ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let mut pen = Pen {
            ui,
            s: &mut self.rynth_sort,
            v: &screen,
            items: &items,
            focus: &mut focus,
            in_hand,
            out: asked,
        };
        pen.frame(panel);
        pen.ui.flush_text();
        let held = pen.s.resizing.is_some();
        let Pen {
            mut ui, out: asked, ..
        } = pen;
        // A window of its own on the desktop keeps its size.
        if !popped {
            draw_corner(&mut ui, panel, theme, held);
        }
        let (controls, lines, tip) = ui.finish();
        self.typing_field = focus;
        self.rynth_sort.controls = controls;
        self.rynth_sort.lines = lines;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        if let Some(it) = asked.lift.and_then(|id| items.get(&id)) {
            *ctx.drag = Some(crate::ui::Drag {
                item: it.id,
                look: Some((*it).clone()),
                spell_look: None,
                from_shortcut: None,
                icon: it.ac_icon,
                origin: ctx.input.mouse,
                active: false,
                on_click: None,
                spell: None,
                from_spell_slot: None,
                component: false,
                stance: None,
                command: None,
                button: None,
            });
        }
        if asked.settings {
            self.open_rynth_settings(super::rynth_settings::SORTING_TAB, ctx.time);
        }
        if let Some(id) = asked.select {
            out.requests.push(UiRequest::Select(ObjectId(id)));
        }
        for a in asked.asks {
            self.automation.request(AutomationRequest::Sort(a));
        }
    }
}

impl RynthSortWindow {
    /// What became of the tile pressed: a click opens its sheet, and a drag is told to the sorter
    /// as it starts and ends, so a sort leaves the item in hand alone.
    fn follow_press(&mut self, down: bool, in_hand: Option<u32>, ready: bool, out: &mut Asked) {
        let Some(id) = self.pressed else {
            return;
        };
        if !self.dragging && in_hand == Some(id) {
            self.dragging = true;
            out.asks.push(ScreenAsk::Dragged(id));
        }
        if down {
            return;
        }
        self.pressed = None;
        if std::mem::take(&mut self.dragging) {
            out.asks.push(ScreenAsk::Dropped(id));
        } else if ready && self.sheet.is_none() {
            self.show(Sheet::Item(id));
        }
    }
}
