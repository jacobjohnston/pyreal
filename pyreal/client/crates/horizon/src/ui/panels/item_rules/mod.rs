//! The Items window: RynthAi's Items panel (RynthCore `rc/2026.11.next` `ItemsFace.cs`) over the
//! item lists Pyreal's automation uses, opened by name (`items`) or from the RynthAi panel.
//!
//! Its Weapons list is Auto-Combat's weapons list: what a rule set to Auto picks from, the caster
//! it debuffs with and the shield it puts on, the first of each kind first. A shield's No buff is
//! Auto-Buff's. Its Consumable Items are the character's item list: kits and potions go to
//! Auto-Heal first, mana stones and charges to Recharge Items, and pet essences to Auto-Combat's
//! summons. Its Mana section is Recharge Items, and its stone tapping is the Rynth looter's Mana
//! Tap, the same settings as the Settings window's Looting rows. The marks stay in the
//! Inventory, which it opens.
//!
//! The panel only draws and asks: its changes go out as
//! [`AutomationRequest::Items`], and the lists come in as [`ItemsView`].

pub mod model;
mod pen;
mod sections;

use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::Ui;

use super::automation::AutomationRequest;
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;

use pen::{Ask, Pen, Typing};

/// What a carried item is, as Auto-Combat reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarriedKind {
    Melee,
    Missile,
    Thrown,
    Caster,
    Shield,
    /// A combat pet's essence.
    Essence,
}

/// A weapon, shield or essence the character carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    pub id: u32,
    pub name: String,
    pub kind: CarriedKind,
    /// In hand now.
    pub held: bool,
    /// The damage it deals, as the item says it; none for a shield or an essence.
    pub element: Option<String>,
}

/// The lists as the client last told them, with what is carried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemsView {
    /// A character's lists came: none while no character is in the world.
    pub loaded: bool,
    /// Auto-Combat's weapons list, in order.
    pub weapons: Vec<String>,
    /// The weapon fought with where a rule names none, as the Monsters window sets it.
    pub weapon: Option<String>,
    /// The caster Auto-Combat's own settings name; none for the list's first.
    pub caster: Option<String>,
    /// The items Auto-Buff leaves alone, by name.
    pub no_buff: Vec<String>,
    /// The consumables, in order: each name with its kind key ([`model::KINDS`]).
    pub consumables: Vec<(String, String)>,
    /// Recharge Items is on, and its line in percent.
    pub recharge: bool,
    pub recharge_below: u32,
    pub carried: Vec<Carried>,
}

/// What the window asks of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemsAsk {
    /// The weapons list, whole, in its new order.
    Weapons(Vec<String>),
    /// Leave an item unbuffed (true), or buff it again.
    NoBuff(String, bool),
    /// The consumables, whole.
    Consumables(Vec<(String, String)>),
    /// Recharge Items on or off.
    Recharge(bool),
    /// Refill a worn item under this percent of its mana.
    RechargeBelow(u32),
}

/// What `a` changes in `v`, so the window shows it before the client's next word.
pub fn apply(v: &mut ItemsView, a: &ItemsAsk) {
    match a {
        ItemsAsk::Weapons(w) => v.weapons.clone_from(w),
        ItemsAsk::NoBuff(name, never) => {
            v.no_buff.retain(|n| !n.eq_ignore_ascii_case(name));
            if *never {
                v.no_buff.push(name.clone());
            }
        }
        ItemsAsk::Consumables(c) => {
            // The essences follow the rest, as the client keeps them.
            let (pets, rest): (Vec<_>, Vec<_>) = c.iter().cloned().partition(|(_, k)| k == "pet");
            v.consumables = rest.into_iter().chain(pets).collect();
        }
        ItemsAsk::Recharge(on) => v.recharge = *on,
        ItemsAsk::RechargeBelow(p) => v.recharge_below = *p,
    }
}

/// How often the client is asked for the lists while the window is open.
const VIEW_EVERY: f64 = 0.5;

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct ItemRulesPanel {
    /// The lists as last told.
    pub view: ItemsView,
    /// The consumable row whose type list is open.
    picking: Option<usize>,
    popup_rect: Option<Rect>,
    typing: Vec<Typing>,
    scroll: f32,
    /// The height the lists took last frame, for the scroll.
    content: f32,
    asked_at: Option<f64>,
    drawn_at: f64,
    /// What the last press said, under the buttons at the top.
    pub said: Option<String>,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window and its tooltips showed this frame, for tests.
    pub texts: Vec<String>,
}

impl ItemRulesPanel {
    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        !self.typing.is_empty()
    }

    /// Escape is the window's own while a box has the keyboard or the type list is open.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing() || self.picking.is_some()
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.typing.clear();
        self.picking = None;
        self.popup_rect = None;
        self.asked_at = None;
        self.said = None;
    }

    /// Whether the client is to tell the lists now: at once on opening, then twice a second.
    pub fn view_wanted(&mut self) -> bool {
        let due = self
            .asked_at
            .is_none_or(|at| self.drawn_at - at >= VIEW_EVERY || self.drawn_at < at);
        if due {
            self.asked_at = Some(self.drawn_at);
        }
        due
    }

    /// The lists as the client tells them.
    pub fn set_view(&mut self, view: ItemsView) {
        self.view = view;
    }
}

/// What a frame is drawn from.
pub(super) struct Data {
    pub view: ItemsView,
    /// The Rynth looter's Mana Tap settings.
    pub tapping: Tapping,
    /// The names of everything in the packs and worn.
    pub pack: Vec<String>,
    /// The object selected, by id and name.
    pub selected: Option<(u32, String)>,
}

impl Windows {
    /// The Items window's body.
    pub(super) fn item_rules_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let pack: Vec<String> = state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
            .chain(state.equipped.iter())
            .map(|i| i.name.clone())
            .collect();
        let data = Data {
            tapping: self.tapping(state),
            view: self.item_rules.view.clone(),
            pack,
            selected: state.target.as_ref().map(|t| (t.id.0, t.name.clone())),
        };
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.rynthai.state.prefs.size;
        let panel = &mut self.item_rules;
        panel.drawn_at = ctx.time;
        let mut pen = Pen {
            ui: Ui::with_theme(p, ctx, size, theme),
            s: panel,
            data: &data,
            asks: Vec::new(),
            whole: Vec::new(),
        };
        pen.frame(body, state.in_world);
        pen.ui.flush_text();
        let Pen {
            ui, asks, whole, ..
        } = pen;
        let (controls, mut texts, tip) = ui.finish();
        texts.extend(whole);
        if let Some((title, lines)) = &tip {
            texts.push(title.clone());
            texts.extend(lines.iter().cloned());
        }
        let panel = &mut self.item_rules;
        panel.controls = controls;
        panel.texts = texts;
        if self.tip.is_none() {
            self.tip = tip;
        }
        let now = ctx.time;
        for ask in asks {
            match ask {
                Ask::Lists(a) => {
                    apply(&mut self.item_rules.view, &a);
                    self.automation.request(AutomationRequest::Items(a));
                }
                Ask::Open(id) => self.open(id, now),
                Ask::Knob(key, word) => {
                    self.automation.view.knobs.insert(key, word.clone());
                    self.automation.request(AutomationRequest::Knob(key, word));
                }
            }
        }
    }

    /// The Rynth looter's Mana Tap settings as the client last told them.
    fn tapping(&self, state: &GameState) -> Tapping {
        let a = &self.automation.view;
        let knob = |key: &str| a.knobs.get(key).filter(|_| state.in_world);
        let whole = |key: &str, or: u32| {
            knob(key)
                .and_then(|w| w.trim().parse::<u32>().ok())
                .unwrap_or(or)
        };
        let held = if knob("rynth.mana_tapping").is_none() {
            Some(TAPPING_IN_WORLD)
        } else if a.loot.as_ref().is_some_and(|l| !l.rynth) {
            Some(TAPPING_RYNTH)
        } else {
            None
        };
        Tapping {
            on: knob("rynth.mana_tapping").is_some_and(|w| w == "yes"),
            keep: whole("rynth.mana_stones_keep", 5),
            least: whole("rynth.mana_tap_min", 2500),
            held,
        }
    }
}

/// Why the tapping settings can't be set.
const TAPPING_IN_WORLD: &str =
    "These are the character's own settings, set once you are in the world.";
const TAPPING_RYNTH: &str =
    "Mana stone tapping is the Rynth looter's. Pick it under Looting to use it.";

/// The Rynth looter's Mana Tap settings, for the Mana section.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tapping {
    pub on: bool,
    /// Mana stones looted up to.
    pub keep: u32,
    /// The least mana an item must hold to be taken and drained.
    pub least: u32,
    /// Why they can't be set now.
    pub held: Option<&'static str>,
}
