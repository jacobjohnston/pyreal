//! The RynthSuite Settings window: RynthAi's Settings panel (RynthCore's `SettingsFace`, over its
//! `SettingsSchema`) ported as it is, with a row for every setting RynthAi has, in its order, with
//! its label, tooltip, kind, range, default and the condition that shows it.
//!
//! A row is either **ported**, bound to a Pyreal setting that it reads and writes live, or
//! **not ported yet**: drawn as RynthAi draws it, greyed, unclickable, with a badge at its right
//! end and a tooltip saying what Pyreal is missing, so the window is also the map of what is left
//! to build. [`ports`] is the one table that says which is which and why. Builds without the
//! `rynth-unported` feature (stable releases) leave the unported rows and the counts out.
//!
//! The panel only draws and asks. Where a setting already has a window of its own it reads that
//! window's view and asks what that window asks (the dashboard's ranges and Auto-Heal lines, Where
//! to Hunt, Auto-Loot's row, the feature switches, Staying Safe, Pyreal's own options). A setting
//! only the engine holds is read from [`AutomationView::knobs`] and asked for by its name
//! ([`AutomationRequest::Knob`]).
//!
//! [`AutomationView::knobs`]: crate::ui::panels::automation::AutomationView::knobs
//! [`AutomationRequest::Knob`]: crate::ui::panels::automation::AutomationRequest::Knob

pub mod audit;
mod bind;
mod draw;
mod frame;
mod hotkeys;
pub mod ports;
pub mod schema;

use std::collections::HashMap;

use pyreal_rynthai_panel::Setting;

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::Outcome;

pub use bind::{
    gate_of, Bind, Client, Code, HuntField, LandField, LootField, MarkField, Press, HUD_ELEMENTS,
    LAYOUT_OPEN, LOG_FOLDER, NOTHING_POPPED, NO_CHARACTER, NO_CORPSE, NO_FOLDER,
};
pub use ports::{Gap, Port, Status};

/// The tab with the hotkeys editor, which `/rc hotkeys` opens.
pub const HOTKEYS_TAB: &str = "Hotkeys";

/// What a row asked of the HUD's layout, carried out by the interface after the windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HudAsk {
    /// Keep the layout as it stands and close the HUD Layout window.
    Keep,
    /// Give the element of this name this size.
    Size(&'static str, f32),
}

/// A value of a setting as the window holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Bool(bool),
    /// A whole or fractional number, in RynthAi's units.
    Num(f64),
    /// The place of the chosen item in a list.
    Pick(usize),
    Text(String),
}

// A value is a number the player typed or a window read, never a NaN, so it equals itself.
impl Eq for Val {}

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A heading over the rows under it.
    Section,
    Spacer,
    /// A line of small words.
    Note,
    /// A line RynthAi fills in from what is running; it has none here.
    Status,
    Bool {
        default: bool,
    },
    Int {
        default: i32,
        min: i32,
        max: i32,
        step: i32,
    },
    Float {
        default: f32,
        min: f32,
        max: f32,
        step: f32,
    },
    Combo {
        default: usize,
        items: &'static [&'static str],
    },
    Text {
        default: &'static str,
        hint: &'static str,
    },
    Colour {
        default: u32,
    },
    Button {
        caption: &'static str,
    },
    /// RynthAi's trace categories.
    Trace,
    /// RynthCore's hotkeys editor (the Hotkeys tab).
    Hotkeys,
}

/// When a row is drawn: RynthAi re-evaluates this every frame. A row whose value another row
/// holds follows that row's value as the window has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cond {
    Always,
    /// Never: what the row would say is not a thing Pyreal has.
    Never,
    /// The row of this id is on (or not 0).
    Is(&'static str),
    Not(&'static str),
    Eq(&'static str, i32),
    Ne(&'static str, i32),
    /// The text row of this id is not empty.
    Filled(&'static str),
}

/// One row of a tab.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// `tab/section/label`, as slugs; empty for what is no setting (headings, spacers, notes).
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    /// RynthAi's tooltip.
    pub tip: &'static str,
    pub when: Cond,
}

impl Row {
    pub const fn hotkeys(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Hotkeys, label, tip, when)
    }

    const fn new(
        id: &'static str,
        kind: Kind,
        label: &'static str,
        tip: &'static str,
        when: Cond,
    ) -> Self {
        Self {
            id,
            kind,
            label,
            tip,
            when,
        }
    }

    pub const fn section(label: &'static str) -> Self {
        Self::new("", Kind::Section, label, "", Cond::Always)
    }

    pub const fn spacer() -> Self {
        Self::new("", Kind::Spacer, "", "", Cond::Always)
    }

    pub const fn note(label: &'static str, when: Cond) -> Self {
        Self::new("", Kind::Note, label, "", when)
    }

    pub const fn status(id: &'static str, label: &'static str, when: Cond) -> Self {
        let _ = id;
        Self::new("", Kind::Status, label, "", when)
    }

    pub const fn boolean(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: bool,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Bool { default }, label, tip, when)
    }

    pub const fn int(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: i32,
        (min, max, step): (i32, i32, i32),
        when: Cond,
    ) -> Self {
        Self::new(
            id,
            Kind::Int {
                default,
                min,
                max,
                step,
            },
            label,
            tip,
            when,
        )
    }

    pub const fn float(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: f32,
        (min, max, step): (f32, f32, f32),
        when: Cond,
    ) -> Self {
        Self::new(
            id,
            Kind::Float {
                default,
                min,
                max,
                step,
            },
            label,
            tip,
            when,
        )
    }

    pub const fn combo(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: usize,
        items: &'static [&'static str],
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Combo { default, items }, label, tip, when)
    }

    pub const fn text(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: &'static str,
        hint: &'static str,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Text { default, hint }, label, tip, when)
    }

    pub const fn colour(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        default: u32,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Colour { default }, label, tip, when)
    }

    pub const fn button(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        caption: &'static str,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Button { caption }, label, tip, when)
    }

    pub const fn trace(
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        when: Cond,
    ) -> Self {
        Self::new(id, Kind::Trace, label, tip, when)
    }

    /// Whether the row is a setting the player can change or press: what the totals count.
    #[must_use]
    pub const fn is_setting(&self) -> bool {
        !matches!(
            self.kind,
            Kind::Section | Kind::Spacer | Kind::Note | Kind::Status
        )
    }

    /// The value the row has before anything is set.
    #[must_use]
    pub fn default_value(&self) -> Val {
        match self.kind {
            Kind::Bool { default } => Val::Bool(default),
            Kind::Int { default, .. } => Val::Num(f64::from(default)),
            Kind::Float { default, .. } => Val::Num(f64::from(default)),
            Kind::Combo { default, .. } => Val::Pick(default),
            Kind::Text { default, .. } => Val::Text(default.to_owned()),
            Kind::Colour { default } => Val::Num(f64::from(default)),
            _ => Val::Bool(false),
        }
    }
}

/// One tab: its name, the heading of the group it starts, and its rows in order.
#[derive(Debug, Clone, Copy)]
pub struct Tab {
    pub name: &'static str,
    pub group: Option<&'static str>,
    pub rows: &'static [Row],
}

/// The tabs, in RynthAi's order.
#[must_use]
pub fn tabs() -> &'static [Tab] {
    &schema::TABS
}

/// The setting rows (what the totals count) of every tab.
pub fn setting_rows() -> impl Iterator<Item = (&'static Tab, &'static Row)> {
    tabs().iter().flat_map(|t| {
        t.rows
            .iter()
            .filter(|r| r.is_setting())
            .map(move |r| (t, r))
    })
}

/// A box being typed into.
#[derive(Debug, Clone)]
pub(super) struct Typing {
    key: String,
    text: String,
    was: String,
    taking: bool,
    down: bool,
    at: f64,
}

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct RynthSettingsPanel {
    /// The tab shown, by its place in [`tabs`].
    pub tab: usize,
    /// Rows with nothing behind them left out.
    pub hide_missing: bool,
    /// How far the rows are scrolled, in screen pixels.
    pub scroll: f32,
    content: f32,
    typing: Vec<Typing>,
    /// The list that is open, by its row's id, and where it hangs from.
    picking: Option<&'static str>,
    popup_rect: Option<Rect>,
    /// The pin menu that is open: the row's id and where it was asked.
    pin_menu: Option<(&'static str, (f32, f32))>,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window and its tooltips showed this frame, for tests.
    pub texts: Vec<String>,
    /// The sizes of the HUD elements the window changes ([`HUD_ELEMENTS`]), told by the
    /// interface each frame.
    pub hud_sizes: HashMap<&'static str, f32>,
    /// What the rows asked of the HUD's layout, for the interface to take.
    pub hud_asks: Vec<HudAsk>,
    /// The eight colours Pyreal's Theme draws in the scheme in use, as of the last frame drawn.
    pub scheme_colours: Option<pyreal_rynthai_panel::theme::Custom>,
}

impl RynthSettingsPanel {
    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        !self.typing.is_empty()
    }

    /// Escape is the window's own while a box has the keyboard or a list or menu is open.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing() || self.picking.is_some() || self.pin_menu.is_some()
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.typing.clear();
        self.picking = None;
        self.popup_rect = None;
        self.pin_menu = None;
    }

    /// The tab asked for by its name, if there is one.
    pub fn show_tab(&mut self, name: &str) -> bool {
        match tabs()
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
        {
            Some(i) => {
                self.tab = i;
                self.scroll = 0.0;
                self.picking = None;
                true
            }
            None => false,
        }
    }
}

/// What a frame is drawn from.
pub(super) struct Data {
    /// The ported rows that have a value now, by id.
    pub live: HashMap<&'static str, Val>,
    /// The ported rows that can't be used now and why.
    pub held: HashMap<&'static str, String>,
    /// Lists whose items come from the engine.
    pub items: HashMap<&'static str, Vec<String>>,
    pub pinned: Vec<Setting>,
    /// What isn't ported yet is drawn, greyed, with its counts; otherwise it is left out.
    pub unported: bool,
    /// Pyreal's own key bindings, each key with what it does, where they can be read: what the
    /// hotkeys editor warns a key takes from the game.
    pub game_keys: Option<Vec<(crate::ui::hotkeys::KeyCombo, String)>>,
    /// The loaded meta's states, for Set the meta state.
    pub meta_states: Vec<String>,
}

impl Data {
    /// The value row `r` shows: the setting's, or its default.
    pub fn value(&self, r: &Row) -> Val {
        self.live
            .get(r.id)
            .cloned()
            .unwrap_or_else(|| r.default_value())
    }

    /// Whether `c` holds, as the rows it names stand.
    pub fn holds(&self, c: Cond) -> bool {
        let of = |id: &str| {
            tabs()
                .iter()
                .flat_map(|t| t.rows.iter())
                .find(|r| r.id == id)
                .map_or(Val::Bool(false), |r| self.value(r))
        };
        let num = |v: Val| match v {
            Val::Bool(b) => i64::from(b),
            Val::Num(n) => pyreal_primitives::num::to_i64_f64(n.round()),
            Val::Pick(i) => i64::try_from(i).unwrap_or(0),
            Val::Text(_) => 0,
        };
        match c {
            Cond::Always => true,
            Cond::Never => false,
            Cond::Is(id) => num(of(id)) != 0,
            Cond::Not(id) => num(of(id)) == 0,
            Cond::Eq(id, n) => num(of(id)) == i64::from(n),
            Cond::Ne(id, n) => num(of(id)) != i64::from(n),
            Cond::Filled(id) => matches!(of(id), Val::Text(t) if !t.trim().is_empty()),
        }
    }
}

impl Windows {
    /// The RynthSuite Settings window's body.
    pub(super) fn rynth_settings_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let pyreal =
            pyreal_rynthai_panel::theme::Theme::pyreal(ctx.colours.text(), ctx.colours.dim());
        self.rynth_settings.scheme_colours = Some(pyreal.shown(p.art));
        let data = self.rynth_data(state);
        let size = self.rynthai.state.prefs.size;
        let panel = &mut self.rynth_settings;
        let hk = &mut self.hotkeys;
        panel.controls.clear();
        panel.texts.clear();
        let theme =
            pyreal_rynthai_panel::theme::Theme::of(ctx, self.options_page.rynth_colours.custom());
        let mut pen = draw::Pen {
            ui: pyreal_rynthai_panel::ui::Ui::with_theme(p, ctx, size, theme),
            s: panel,
            hk,
            data: &data,
            asks: Vec::new(),
        };
        pen.frame(body);
        let draw::Pen { ui, s, asks, .. } = pen;
        let (controls, texts, tip) = ui.finish();
        s.controls.extend(controls);
        s.texts.extend(texts);
        if let Some((title, lines)) = &tip {
            s.texts.push(title.clone());
            s.texts.extend(lines.iter().cloned());
        }
        if self.tip.is_none() {
            self.tip = tip;
        }
        let now = ctx.time;
        for ask in asks {
            match ask {
                draw::Ask::Set(id, val) => self.rynth_write(state, id, &val, now, out),
                draw::Ask::Open(id) => self.open(id, now),
                draw::Ask::Pin(setting) => {
                    let pinned = &mut self.rynthai.state.prefs.pinned;
                    if let Some(i) = pinned.iter().position(|s| *s == setting) {
                        pinned.remove(i);
                    } else {
                        pinned.push(setting);
                    }
                    self.rynthai.save();
                }
            }
        }
    }

    /// The value each ported row reads now, by its id: what the window shows them with.
    #[must_use]
    pub fn rynth_live(&self, state: &GameState) -> HashMap<&'static str, Val> {
        bind::data(self, state).live
    }

    /// Why each held row is held, by its id.
    #[must_use]
    pub fn rynth_held(&self, state: &GameState) -> HashMap<&'static str, String> {
        bind::data(self, state).held
    }

    /// What the window shows rows from this frame.
    fn rynth_data(&self, state: &GameState) -> Data {
        bind::data(self, state)
    }
}

/// The window to open for the dashboard's Settings launcher.
pub const WINDOW: WindowId = WindowId::RynthSettings;
