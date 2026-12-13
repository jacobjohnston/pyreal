//! The Monsters window: RynthAi's Monsters panel (its Damage panel and Monster Detail,
//! RynthSuite `rc/2026.11.next` with RynthCore's `DamageFace.cs` and `DamageDetailFace.cs`)
//! over Auto-Combat's monster rules, opened from the RynthAi panel's Monsters control.
//!
//! The table lists the monsters met, in sight or named by a rule, with the DEFAULT row on top;
//! above it the name rules; behind a monster's name its detail. What a row shows in gold the
//! player set; what it shows dim comes from the rules that cover it. A change to a monster
//! without a rule of its own gives it one. Where Pyreal has nothing behind one of RynthAi's
//! controls it is drawn greyed and says why.
//!
//! The panel only draws and asks: its changes go out as the Automation window's
//! [`CombatRequest`]s, and what the client knows of each monster comes in as [`MonsterFacts`].

mod detail;
pub mod model;
mod pen;
mod pets;
mod popup;
mod table;

use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::automation::{CombatPage, CombatRequest};
use super::Windows;
use crate::draw::Rect;
use crate::ui::game::{BlipKind, GameState};
use crate::ui::input::vk;
use crate::ui::kit::Ctx;
use crate::ui::monsters::{plain_name, Monster, Monsters};
use crate::ui::paint::{Align, Painter};

pub use pen::Who;
use pen::{Ask, Pen, Typing};
use popup::Popup;
use table::Column;

/// What Auto-Combat does where a rule says nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FightView {
    /// The weapon it fights with where a rule names none; `None` what is held.
    pub weapon: Option<String>,
    /// The off hand's name.
    pub off_hand: String,
    /// The attack height's name.
    pub height: String,
    /// The attack power in words ("85 percent").
    pub power: String,
}

/// Where a monster's health comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HealthFrom {
    #[default]
    Appraised,
    /// The character's kills of the name this session.
    Kills,
}

/// What the client knows of the monsters of one name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MonsterFact {
    pub name: String,
    pub health: Option<(u32, HealthFrom)>,
    /// What gets through of each damage type, by its key, where the weakness tables know it.
    pub shares: Vec<(String, f32)>,
    /// The types it is weak to, best first, by key.
    pub weak: Vec<String>,
    /// The weakness row in a sentence.
    pub says: String,
}

/// Auto-Combat's summoning and pull-away settings, which the DEFAULT page sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetsView {
    /// Summon combat pets from the essences carried.
    pub summon: bool,
    /// How near the monsters stand for a pet, metres.
    pub range: u32,
    /// How many monsters must be that near.
    pub monsters: u32,
    /// Refill an empty essence with an Encapsulated Spirit.
    pub refill: bool,
    /// The element preferred where a rule names none, by key; `None` by the monster's weakness.
    pub element: Option<String>,
    /// The combat essences carried, as "name (charges)".
    pub essences: Vec<String>,
    /// How far a pull-away drags a monster, metres.
    pub kite_metres: u32,
    /// Land a hit before fleeing, so it follows.
    pub kite_tag_first: bool,
}

impl Default for PetsView {
    fn default() -> Self {
        Self {
            summon: false,
            range: 5,
            monsters: 1,
            refill: true,
            element: None,
            essences: Vec::new(),
            kite_metres: 20,
            kite_tag_first: true,
        }
    }
}

/// What the client knows for the panel: the fight's own settings and the monsters asked about.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MonsterFacts {
    pub fight: FightView,
    pub monsters: Vec<MonsterFact>,
    /// Summoning and pull-away.
    pub pets: PetsView,
    /// The shields and off-hand weapons carried, by name, for a rule's particular off hand.
    pub off_hands: Vec<String>,
}

/// The page shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    List,
    /// One rule or monster in detail.
    Detail(Who),
}

/// How often the client is asked what it knows, while nothing new is shown.
const FACTS_EVERY: f64 = 1.0;
/// The kit's text boxes' numbers.
const SEARCH_BOX: u32 = 0x4D6F_6E02;
const NAME_BOX: u32 = 0x4D6F_6E03;
const EXPRESSION_BOX: u32 = 0x4D6F_6E04;

/// The window's state between frames.
#[derive(Debug, Default)]
pub struct MonsterRulesPanel {
    pub page: Page,
    /// The words typed into the search box.
    pub search: String,
    /// The name part typed for a new name rule.
    pub new_name: String,
    /// The match expression typed for a new rule.
    pub new_expression: String,
    /// The name rules are listed.
    pub rules_open: bool,
    /// Nearby monsters are not listed first. It is on until a person turns it off, so the
    /// field is the off, and the derived default is on.
    pub nearby_off: bool,
    /// The column sorted by, and whether the other way round.
    sort: Option<(Column, bool)>,
    /// Only the monsters fought with this weapon.
    weapon_filter: Option<super::automation::WeaponPick>,
    /// The search or name box with the keyboard.
    focus: u32,
    typing: Vec<Typing>,
    popup: Option<Popup>,
    /// Where the popup stood last frame.
    popup_rect: Option<Rect>,
    popup_scroll: f32,
    rules_scroll: f32,
    table_scroll: f32,
    /// The name rule whose X was pressed once.
    delete_rule: Option<String>,
    /// The detail page asked to remove, waiting for a yes.
    confirm: bool,
    /// What the client knows, as last told.
    facts: MonsterFacts,
    /// The monsters drawn, to ask the client about.
    wanted: Vec<String>,
    asked: Vec<String>,
    asked_at: Option<f64>,
    drawn_at: f64,
    /// The window's controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line of text the window showed this frame, for tests.
    pub texts: Vec<String>,
}

impl MonsterRulesPanel {
    /// A summoning setting another window changed, shown here before the client's next word.
    pub(in crate::ui::panels) fn note_pets(&mut self, a: &super::automation::PetsAsk) {
        pets::apply(&mut self.facts.pets, a);
    }

    /// A box of the window has the keyboard.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.focus != 0 || !self.typing.is_empty()
    }

    /// Escape is the window's own: it leaves a box, a list or a question.
    #[must_use]
    pub fn takes_escape(&self) -> bool {
        self.typing() || self.popup.is_some() || self.confirm
    }

    /// Escape on the detail page goes back to the list. Whether it did.
    pub fn leave_page(&mut self) -> bool {
        let on = self.page != Page::List;
        self.page = Page::List;
        on
    }

    /// The window is closed: what was open in it is let go.
    pub fn closed(&mut self) {
        self.focus = 0;
        self.typing.clear();
        self.popup = None;
        self.popup_rect = None;
        self.confirm = false;
        self.delete_rule = None;
        self.asked_at = None;
    }

    /// The monsters to ask the client about now: when what is shown changed, and once a second.
    pub fn facts_wanted(&mut self) -> Option<Vec<String>> {
        let due = self
            .asked_at
            .is_none_or(|at| self.drawn_at - at >= FACTS_EVERY || self.drawn_at < at);
        if !due && self.asked == self.wanted {
            return None;
        }
        self.asked.clone_from(&self.wanted);
        self.asked_at = Some(self.drawn_at);
        Some(self.wanted.clone())
    }

    /// What the client knows.
    pub fn set_facts(&mut self, facts: MonsterFacts) {
        self.facts = facts;
    }
}

/// What a frame is drawn from.
pub(super) struct Data<'d> {
    pub combat: &'d CombatPage,
    /// The monsters observed, where the world allows showing them.
    pub observed: Option<&'d Monsters>,
    /// The names of the monsters in sight.
    pub nearby: Vec<String>,
    pub facts: MonsterFacts,
}

impl Data<'_> {
    /// What was observed of the monsters named `name`.
    pub fn record(&self, name: &str) -> Option<&Monster> {
        self.observed?.by_name.get(&plain_name(name).to_lowercase())
    }

    pub fn fact(&self, name: &str) -> Option<&MonsterFact> {
        self.facts
            .monsters
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The name of the monster selected.
    pub fn selected(&self) -> Option<(u32, &str)> {
        self.combat
            .selected
            .as_ref()
            .map(|(id, n)| (*id, n.as_str()))
    }
}

impl Windows {
    /// The Monsters window's body.
    pub(super) fn monster_rules_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let mut nearby: Vec<String> = state
            .blips
            .iter()
            .filter(|b| b.kind == BlipKind::Creature && !b.name.is_empty())
            .map(|b| plain_name(&b.name).to_owned())
            .collect();
        nearby.sort();
        nearby.dedup();
        let facts = std::mem::take(&mut self.monster_rules.facts);
        let data = Data {
            combat: &self.automation.view.combat,
            observed: self.monsters_allowed.then_some(&self.monsters),
            nearby,
            facts,
        };
        let panel = &mut self.monster_rules;
        panel.controls.clear();
        panel.texts.clear();
        panel.drawn_at = ctx.time;
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        // At the dashboard's size, as every RynthSuite view.
        let size = self.rynthai.state.prefs.size;
        let mut pen = Pen {
            rules: data.combat.rules.clone(),
            ui: Ui::with_theme(p, ctx, size, theme),
            s: panel,
            data: &data,
            asks: Vec::new(),
        };
        pen.frame(body, state.in_world);
        pen.ui.flush_text();
        let Pen { ui, asks, .. } = pen;
        let (controls, texts, tip) = ui.finish();
        self.monster_rules.controls = controls;
        self.monster_rules.texts.extend(texts);
        self.monster_rules.facts = data.facts;
        if self.tip.is_none() {
            self.tip = tip;
        }
        for ask in asks {
            self.monster_rules_ask(ask);
        }
    }

    fn monster_rules_ask(&mut self, ask: Ask) {
        let rules = &mut self.automation.view.combat.rules;
        match ask {
            Ask::Rule { at, rule } => {
                model::put(rules, at, (*rule).clone());
                self.automation
                    .combat_request(CombatRequest::SetRule { at, rule });
            }
            Ask::Remove(at) => {
                if at < rules.len() {
                    rules.remove(at);
                    self.automation
                        .combat_request(CombatRequest::RemoveRule(at));
                }
            }
            Ask::Forget(name) => self.monsters.forget(plain_name(&name)),
            Ask::Test(id) => self.automation.combat_request(CombatRequest::Test(id)),
            Ask::ResetStats => self.monsters.reset_stats(),
            Ask::Pets(a) => {
                // Shown at once; the client's next word confirms it.
                pets::apply(&mut self.monster_rules.facts.pets, &a);
                self.automation.combat_request(CombatRequest::Pets(a));
            }
        }
    }
}

impl Pen<'_, '_, '_, '_> {
    fn frame(&mut self, body: Rect, in_world: bool) {
        if !in_world || self.rules.is_empty() {
            self.s.wanted.clear();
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
        let covered = self.cover();
        match self.s.page.clone() {
            Page::List => self.list(body),
            Page::Detail(who) => self.detail(body, &who),
        }
        self.popup(body, covered);
    }

    /// Escape outside a box closes the list or the question open; the windows leave the page.
    fn escape(&mut self) {
        if self.s.typing() || !self.ui.ctx.input.keys.contains(&vk::ESCAPE) {
            return;
        }
        if self.s.popup.is_some() {
            self.s.popup = None;
        } else if self.s.confirm {
            self.s.confirm = false;
        } else {
            return;
        }
        self.ui.ctx.input.take_key(vk::ESCAPE);
    }

    /// Opens the detail page of `who`.
    pub(super) fn show(&mut self, who: Who) {
        self.s.page = Page::Detail(who);
        self.s.popup = None;
        self.s.confirm = false;
    }
}
