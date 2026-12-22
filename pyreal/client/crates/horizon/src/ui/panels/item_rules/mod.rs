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
//! Its Pets section is RynthAi's Mini Remote Pets tab: every essence carried, by its type, with
//! three lines of its stats, the combat pets' summon order, the healing pet and the cosmetic pet.
//! The Character menu's Pets and `/ra pets` open the window there.
//!
//! The panel only draws and asks: its changes go out as
//! [`AutomationRequest::Items`], and the lists come in as [`ItemsView`].

pub mod model;
mod pen;
mod pets;
mod sections;

use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::Ui;

use super::automation::AutomationRequest;
use super::{WindowId, Windows};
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
    /// The carried names the character can't use, in lower case, with why ("it needs level 80."):
    /// Add From Pack leaves them out.
    pub unusable: std::collections::BTreeMap<String, String>,
    /// The Pets section, once the client read the essences.
    pub pets: Option<PetsTabView>,
}

/// The types RynthAi's Pets tab sorts essences into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PetKind {
    #[default]
    Combat,
    Healing,
    Cosmetic,
}

impl PetKind {
    pub const ALL: [Self; 3] = [Self::Combat, Self::Healing, Self::Cosmetic];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Combat => "Combat",
            Self::Healing => "Healing",
            Self::Cosmetic => "Cosmetic",
        }
    }
}

/// One essence carried, as the Pets section lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetRowView {
    pub id: u32,
    pub name: String,
    pub kind: PetKind,
    /// The type is the player's own.
    pub assigned: bool,
    /// Ticked for its type: on the summon list, the healing pet or the cosmetic pet.
    pub chosen: bool,
    /// Its place in the summon order.
    pub priority: Option<usize>,
    /// RynthAi's three lines of its stats.
    pub lines: [String; 3],
    /// The damage it deals by name ("Fire"), for the first line's colour.
    pub damage: String,
    /// It has no uses left.
    pub empty: bool,
    /// Its appraisal came.
    pub appraised: bool,
    /// What the sorts go by.
    pub bond: i32,
    pub stored_potency: i32,
    pub active_potency: i32,
    pub breed_ready: bool,
    pub level: i32,
    pub uses: i32,
}

/// The healing and cosmetic pets' settings, as RynthAi's Pets tab keeps them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetCareView {
    pub heal: bool,
    /// The healing pet's essence by name, empty for the first healing essence.
    pub heal_pet: String,
    pub heal_below: u32,
    pub heal_least: u32,
    pub heal_dismiss: bool,
    pub heal_again: u32,
    pub heal_wait: u32,
    /// The cosmetic pet's essence by name, empty for none.
    pub cosmetic_pet: String,
    pub cosmetic_out: bool,
    pub cosmetic_again: u32,
}

impl Default for PetCareView {
    fn default() -> Self {
        Self {
            heal: false,
            heal_pet: String::new(),
            heal_below: 80,
            heal_least: 100,
            heal_dismiss: true,
            heal_again: 2,
            heal_wait: 30,
            cosmetic_pet: String::new(),
            cosmetic_out: false,
            cosmetic_again: 15,
        }
    }
}

/// The Pets section as the client tells it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PetsTabView {
    pub rows: Vec<PetRowView>,
    /// The character's pet out, by name.
    pub active: Option<String>,
    pub heal_status: String,
    pub cosmetic_status: String,
    pub care: PetCareView,
    /// Auto-Combat's summoning: on, how many monsters, refill, and the element by key.
    pub summon: bool,
    pub monsters: u32,
    pub refill: bool,
    /// Refill at or below, in charges; 0 only empty ones.
    pub refill_at: u32,
    pub element: Option<String>,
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
    /// An essence given a type, or sorted by its name again with `None`.
    PetKind(String, Option<PetKind>),
    /// An essence ticked under its type, or not.
    PetPick(String, PetKind, bool),
    /// A listed combat essence one place up the summon order (true) or down.
    PetMove(String, bool),
    /// The healing and cosmetic pets' settings, whole.
    PetCare(PetCareView),
    /// Summon from this essence now, or from the type's ticked one.
    PetSummon(Option<u32>, PetKind),
    /// Dismiss the character's pet out.
    PetDespawn,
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
        ItemsAsk::PetCare(c) => {
            if let Some(p) = &mut v.pets {
                p.care = c.clone();
            }
        }
        ItemsAsk::PetKind(..)
        | ItemsAsk::PetPick(..)
        | ItemsAsk::PetMove(..)
        | ItemsAsk::PetSummon(..)
        | ItemsAsk::PetDespawn => {}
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
    /// The Pets section's type and sort shown, and the essence highlighted.
    pub pet_kind: PetKind,
    pub pet_sort: pets::PetSort,
    pub pet_lit: Option<u32>,
    /// The Pets section's open list: the type, the sort, the element or a row's menu.
    pet_popup: Option<pets::PetPopup>,
    /// When unappraised essences were last appraised, and the essences Scan pack asked for.
    appraised_at: Option<f64>,
    /// The section is to be scrolled to on the next frame, and where it stood in the lists.
    show_pets: bool,
    pets_top: Option<f32>,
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

    /// Escape is the window's own while a box has the keyboard or a list is open.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing() || self.picking.is_some() || self.pet_popup.is_some()
    }

    /// The Pets section is scrolled to on the next frame.
    pub fn show_pets(&mut self) {
        self.show_pets = true;
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.typing.clear();
        self.picking = None;
        self.pet_popup = None;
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
    /// RynthAi's `/ra pets` and the Character menu's Pets: `show`, `hide` or `toggle` the Items
    /// window, at its Pets section when shown.
    pub fn pets_window(&mut self, how: &str, now: f64) {
        let open = self.is_open(WindowId::Items);
        let show = match how {
            "show" => true,
            "hide" => false,
            _ => !open,
        };
        if show {
            self.open(WindowId::Items, now);
            self.item_rules.show_pets();
        } else if open {
            self.close(WindowId::Items);
        }
    }

    /// The Items window's body.
    pub(super) fn item_rules_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut crate::ui::Outcome,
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
                Ask::Summons(a) => {
                    if let Some(p) = &mut self.item_rules.view.pets {
                        pets::apply(p, &a);
                    }
                    self.monster_rules.note_pets(&a);
                    self.automation
                        .combat_request(super::automation::CombatRequest::Pets(a));
                }
                Ask::Appraise(id) => {
                    out.requests
                        .push(pyreal_client_contract::UiRequest::Appraise(
                            pyreal_primitives::ObjectId(id),
                        ))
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
        let held = knob("rynth.mana_tapping")
            .is_none()
            .then_some(TAPPING_IN_WORLD);
        Tapping {
            on: knob("rynth.mana_tapping").is_some_and(|w| w == "yes"),
            macro_off: knob("rynth.mana_tap_macro_off").is_none_or(|w| w == "yes"),
            keep: whole("rynth.mana_stones_keep", 5),
            least: whole("rynth.mana_tap_min", 2500),
            held,
        }
    }
}

/// Why the tapping settings can't be set.
const TAPPING_IN_WORLD: &str =
    "These are the character's own settings, set once you are in the world.";

/// The Rynth looter's Mana Tap settings, for the Mana section.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tapping {
    pub on: bool,
    /// Items taken to drain are drained with Auto-Loot off too.
    pub macro_off: bool,
    /// Mana stones looted up to.
    pub keep: u32,
    /// The least mana an item must hold to be taken and drained.
    pub least: u32,
    /// Why they can't be set now.
    pub held: Option<&'static str>,
}
