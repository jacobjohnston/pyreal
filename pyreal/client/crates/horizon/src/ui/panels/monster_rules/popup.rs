//! The Monsters window's popups: the lists its boxes open, the debuffs of a row and the question
//! before a monster is forgotten.

use super::super::automation::{PetsAsk, RuleView, WeaponPick};
use super::pen::{Look, Pen, Who, SMALL, TEXT};
use super::{model, Page};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;

/// The box of a rule a list sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Weapon,
    OffHand,
    Prefer,
    Damage,
    ExtraVuln,
    Height,
    Power,
    /// The element of the pet summoned against it.
    Pet,
    Kite,
}

/// What a popup is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pop {
    Pick(Who, Field),
    Debuffs(Who),
    WeaponFilter,
    /// "Remove this monster?"
    Forget(String),
    /// The element preferred for a pet where a rule names none.
    PetElement,
    /// "Reset every monster's stats?"
    ResetStats,
}

/// The popup open, and the control it hangs from.
#[derive(Debug, Clone)]
pub(super) struct Popup {
    pub pop: Pop,
    pub anchor: Rect,
}

impl Popup {
    pub fn new(pop: Pop, anchor: Rect) -> Self {
        Self { pop, anchor }
    }
}

/// One line of a list.
struct Item {
    key: String,
    label: String,
    on: bool,
    /// Why it can't be chosen.
    not: Option<&'static str>,
}

/// The pointer taken from what lies under the popup, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

const NO_ITEM_OFF_HAND: &str = "No shield or off-hand weapon is carried to name.";
const NO_NETHER_VULN: &str =
    "The game has no Nether vulnerability spell, so there is none to cast (RynthAi casts none).";
/// What the typed debuffs box says.
pub(super) const OWN_DEBUFFS_TIP: &str = "Spell names, comma separated. A base name (Corrosion \
     Vulnerability Other) casts the best of it you know; a full name casts as it is.";

/// A list's line height, and how many it shows before it scrolls.
const ITEM: f32 = 28.0;
const ITEMS: usize = 12;

impl Pen<'_, '_, '_, '_> {
    pub(super) fn open(&mut self, popup: Popup) {
        self.s.popup = Some(popup);
        self.s.popup_rect = None;
        self.s.popup_scroll = 0.0;
    }

    /// Takes the pointer from what lies under the popup before it is drawn; a press beside the
    /// popup closes it and presses nothing else.
    pub(super) fn cover(&mut self) -> Option<Covered> {
        let r = self.s.popup.as_ref().and(self.s.popup_rect)?;
        let input = &mut *self.ctx.input;
        if r.contains(input.mouse.0, input.mouse.1) {
            let covered = Covered {
                pressed: input.pressed,
                mouse: input.mouse,
                wheel: input.wheel,
            };
            input.pressed = [false; 3];
            input.mouse = (-1.0e6, -1.0e6);
            input.wheel = 0.0;
            return Some(covered);
        }
        if input.pressed[0] || input.pressed[1] {
            input.pressed = [false; 3];
            input.captured = true;
            self.s.popup = None;
        }
        None
    }

    pub(super) fn popup(&mut self, body: Rect, covered: Option<Covered>) {
        if let Some(c) = covered {
            let input = &mut *self.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            // Only the popup's own tooltips show over it.
            self.tip = None;
        }
        let Some(popup) = self.s.popup.clone() else {
            return;
        };
        match popup.pop {
            Pop::Pick(who, field) => {
                let items = self.items(&who, field);
                if let Some(key) = self.list_popup(body, popup.anchor, &items) {
                    self.pick(&who, field, &key);
                    self.s.popup = None;
                }
            }
            Pop::WeaponFilter => {
                let items = self.filter_items();
                if let Some(key) = self.list_popup(body, popup.anchor, &items) {
                    self.s.weapon_filter = (key != "all").then(|| weapon_of(&key));
                    self.s.table_scroll = 0.0;
                    self.s.popup = None;
                }
            }
            Pop::Debuffs(who) => self.debuff_popup(body, popup.anchor, &who),
            Pop::Forget(name) => self.forget_popup(body, popup.anchor, &name),
            Pop::PetElement => {
                let at = self.data.facts.pets.element.clone().unwrap_or_default();
                let mut items = pet_items(&at);
                "By its weakness".clone_into(&mut items[0].label);
                if let Some(key) = self.list_popup(body, popup.anchor, &items) {
                    let element = (!key.is_empty()).then_some(key);
                    self.asks
                        .push(super::pen::Ask::Pets(PetsAsk::Element(element)));
                    self.s.popup = None;
                }
            }
            Pop::ResetStats => self.reset_popup(body, popup.anchor),
        }
    }

    /// Where a popup of `w` by `h` pixels stands: under its control, or over it where there is
    /// no room under, and within the window.
    fn place(&mut self, body: Rect, anchor: Rect, w: f32, h: f32) -> Rect {
        let x = anchor.x.min(body.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else if anchor.y - h >= body.y {
            anchor.y - h - self.u(2.0)
        } else {
            (body.bottom() - h).max(body.y)
        };
        let r = Rect::new(x, y, w, h);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        let ground = self.t.bg | 0xFF00_0000;
        self.fill(r, ground);
        self.rim(r, self.t.accent);
        r
    }

    fn list_popup(&mut self, body: Rect, anchor: Rect, items: &[Item]) -> Option<String> {
        let line = self.u(ITEM);
        let shown = items.len().clamp(1, ITEMS);
        let widest = items
            .iter()
            .map(|i| {
                let style = self.style(TEXT, self.t.text);
                self.p.measure(&style, &i.label)
            })
            .fold(0.0_f32, f32::max);
        let w = (widest + self.u(48.0)).max(anchor.w).min(self.u(360.0));
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list's lines.
        let (lines, all) = (shown as f32, items.len() as f32);
        let r = self.place(body, anchor, w, lines * line + self.u(8.0));
        let area = Rect::new(
            r.x + self.u(4.0),
            r.y + self.u(4.0),
            r.w - self.u(8.0),
            lines * line,
        );
        let mut offset = self.s.popup_scroll;
        kit::scroll(self.p, self.ctx, area, all * line, &mut offset);
        self.s.popup_scroll = offset;
        let first =
            usize::try_from(pyreal_primitives::num::to_i32((offset / line).round())).unwrap_or(0);
        let narrow = if items.len() > ITEMS {
            self.u(14.0)
        } else {
            0.0
        };
        let mut chosen = None;
        for (n, item) in items.iter().skip(first).take(ITEMS).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: at most twelve lines.
            let y = area.y + line * n as f32;
            let ir = Rect::new(area.x, y, area.w - narrow, line);
            let (over, click) = self.hit(&format!("item {}", item.label), ir, item.not.is_none());
            if over && item.not.is_none() {
                self.fill(ir, 0x30FF_FFFF);
            }
            let colour = if item.not.is_some() {
                self.t.faint
            } else if item.on {
                self.t.accent
            } else {
                self.t.text
            };
            let inner = Rect::new(ir.x + self.u(8.0), ir.y, ir.w - self.u(12.0), ir.h);
            self.text(inner, TEXT, colour, Align::Left, &item.label);
            if let (true, Some(why)) = (over, item.not) {
                self.tip(&item.label, &[why]);
            }
            if click {
                chosen = Some(item.key.clone());
            }
        }
        chosen
    }

    fn filter_items(&self) -> Vec<Item> {
        let on = self.s.weapon_filter.as_ref();
        let item = |key: String, label: String, pick: Option<WeaponPick>| Item {
            on: on == pick.as_ref(),
            key,
            label,
            not: None,
        };
        let mut items = vec![
            item("all".into(), "All".into(), None),
            item(
                "default".into(),
                "Default".into(),
                Some(WeaponPick::Default),
            ),
            item("auto".into(), "Auto: best".into(), Some(WeaponPick::Auto)),
        ];
        let mut names = self.data.combat.weapons.clone();
        for r in &self.rules {
            if let WeaponPick::Named(n) = &r.weapon {
                if !names.contains(n) {
                    names.push(n.clone());
                }
            }
        }
        items.extend(
            names
                .into_iter()
                .map(|n| item(format!("n:{n}"), n.clone(), Some(WeaponPick::Named(n)))),
        );
        items
    }

    /// The rule a box of `who` shows: the monster's as it is fought, or the rule itself.
    fn shown_rule(&self, who: &Who) -> Option<RuleView> {
        match who {
            Who::Monster(n) => Some(model::fought(&self.rules, n)),
            _ => self.resolve(who).map(|(_, r)| r),
        }
    }

    fn items(&self, who: &Who, field: Field) -> Vec<Item> {
        let Some(rule) = self.shown_rule(who) else {
            return Vec::new();
        };
        let anything = *who == Who::Anything;
        let keyed = |list: &[(&str, &str)], at: &str| -> Vec<Item> {
            list.iter()
                .map(|(k, n)| Item {
                    key: (*k).to_owned(),
                    label: (*n).to_owned(),
                    on: *k == at,
                    not: None,
                })
                .collect()
        };
        match field {
            Field::Weapon => {
                let fight = self.data.facts.fight.weapon.as_deref();
                // The rule for anything else has no "what you hold": it picks the best, or names
                // a weapon. A named monster's rule may also leave it to that rule.
                let mut picks = if anything {
                    vec![WeaponPick::Auto]
                } else {
                    vec![WeaponPick::Default, WeaponPick::Auto]
                };
                picks.extend(
                    self.data
                        .combat
                        .weapons
                        .iter()
                        .map(|w| WeaponPick::Named(w.clone())),
                );
                // A weapon the rule names that isn't carried stays offered.
                if !picks.contains(&rule.weapon) {
                    picks.push(rule.weapon.clone());
                }
                picks
                    .into_iter()
                    .map(|pick| Item {
                        key: match &pick {
                            WeaponPick::Default => "default".to_owned(),
                            WeaponPick::Auto => "auto".to_owned(),
                            WeaponPick::Named(n) => format!("n:{n}"),
                        },
                        label: model::weapon_words(&pick, anything, fight),
                        on: pick == rule.weapon,
                        not: None,
                    })
                    .collect()
            }
            Field::OffHand => {
                let kind = if rule.off_hand_item.is_some() {
                    "-"
                } else {
                    rule.off_hand.as_deref().unwrap_or("")
                };
                let mut items = keyed(&model::OFF_HANDS, kind);
                if anything {
                    let fight = &self.data.facts.fight.off_hand;
                    if !fight.is_empty() {
                        items[0].label = format!("As set: {fight}");
                    }
                }
                // A particular item: each carried, and one the rule names that isn't.
                let mut names = self.data.facts.off_hands.clone();
                if let Some(n) = &rule.off_hand_item {
                    if !names.iter().any(|o| o.eq_ignore_ascii_case(n)) {
                        names.push(n.clone());
                    }
                }
                if names.is_empty() {
                    items.push(Item {
                        key: String::new(),
                        label: "A particular item".to_owned(),
                        on: false,
                        not: Some(NO_ITEM_OFF_HAND),
                    });
                }
                items.extend(names.into_iter().map(|n| Item {
                    on: rule.off_hand_item.as_deref() == Some(n.as_str()),
                    key: format!("i:{n}"),
                    label: format!("Hold: {n}"),
                    not: None,
                }));
                items
            }
            Field::Pet => pet_items(rule.pet_damage.as_deref().unwrap_or("")),
            Field::Kite => {
                let mut items = keyed(&model::KITES, model::kite_key(rule.kite));
                // The DEFAULT row's own Default is Off.
                if anything {
                    items.retain(|i| !i.key.is_empty());
                    if rule.kite.is_none() {
                        if let Some(off) = items.iter_mut().find(|i| i.key == "off") {
                            off.on = true;
                        }
                    }
                }
                items
            }
            Field::Prefer => keyed(&model::PREFER, &rule.style),
            Field::Damage => keyed(&model::DAMAGE, rule.damage.as_deref().unwrap_or("")),
            Field::ExtraVuln => {
                let at = rule.second_vulnerability.as_deref().unwrap_or("");
                let mut items = keyed(&model::DAMAGE, at);
                "None".clone_into(&mut items[0].label);
                if let Some(nether) = items.iter_mut().find(|i| i.key == "nether") {
                    nether.not = Some(NO_NETHER_VULN);
                }
                items
            }
            Field::Height => keyed(&model::HEIGHTS, rule.height.as_deref().unwrap_or("")),
            Field::Power => {
                let percent = rule.power.parse::<u8>().is_ok();
                let mut items = keyed(&model::POWER_MODES, &rule.power);
                items.push(Item {
                    key: "set".to_owned(),
                    label: "A set percent".to_owned(),
                    on: percent,
                    not: None,
                });
                items
            }
        }
    }

    fn pick(&mut self, who: &Who, field: Field, key: &str) {
        let key = key.to_owned();
        let some = |k: &str| (!k.is_empty()).then(|| k.to_owned());
        self.edit(who, |r| match field {
            Field::Weapon => r.weapon = weapon_of(&key),
            Field::OffHand => match key.strip_prefix("i:") {
                Some(item) => {
                    r.off_hand_item = Some(item.to_owned());
                    r.off_hand = None;
                }
                None => {
                    r.off_hand = some(&key);
                    r.off_hand_item = None;
                }
            },
            Field::Pet => r.pet_damage = some(&key),
            Field::Kite => r.kite = model::kite_of(&key),
            Field::Prefer => r.style.clone_from(&key),
            Field::Damage => r.damage = some(&key),
            Field::ExtraVuln => r.second_vulnerability = some(&key),
            Field::Height => r.height = some(&key),
            Field::Power => {
                if key != "set" {
                    r.power.clone_from(&key);
                } else if r.power.parse::<u8>().is_err() {
                    "100".clone_into(&mut r.power);
                }
            }
        });
    }

    fn debuff_popup(&mut self, body: Rect, anchor: Rect, who: &Who) {
        let Some(rule) = self.shown_rule(who) else {
            self.s.popup = None;
            return;
        };
        let r = self.place(body, anchor, self.u(380.0), self.u(380.0));
        let (x, w) = (r.x + self.u(10.0), r.w - self.u(20.0));
        let mut y = r.y + self.u(8.0);
        let line = self.u(28.0);
        let title = format!("Debuffs \u{b7} {}", who.title());
        self.text(
            Rect::new(x, y, w, line),
            TEXT,
            self.t.text,
            Align::Left,
            &title,
        );
        y += line;
        let own = match who {
            Who::Monster(n) => model::own(&self.rules, n).is_some(),
            _ => true,
        };
        let note = match who {
            Who::Anything => "Every monster that follows DEFAULT uses these.",
            Who::Monster(_) if own => "This monster's own debuffs.",
            Who::Monster(_) => "Following other rules: a change here gives it its own.",
            Who::Rule { .. } => "This rule's own debuffs.",
        };
        self.text(
            Rect::new(x, y, w, line),
            SMALL,
            self.t.dim,
            Align::Left,
            note,
        );
        y += line;
        let half = (w - self.u(8.0)) / 2.0;
        let right = x + half + self.u(8.0);
        let grid = |pen: &mut Self, list: &[model::DebuffRow], y: &mut f32| {
            for (i, d) in list.iter().enumerate() {
                let cx = if i % 2 == 0 { x } else { right };
                pen.debuff_check(who, &rule, d, Rect::new(cx, *y, half, line - pen.u(3.0)));
                if i % 2 == 1 || i + 1 == list.len() {
                    *y += line;
                }
            }
        };
        grid(self, &model::DEBUFFS, &mut y);
        self.text(
            Rect::new(x, y, w, line),
            SMALL,
            self.t.dim,
            Align::Left,
            "Void Magic",
        );
        y += line;
        grid(self, &model::VOID_DEBUFFS, &mut y);
        y += self.u(4.0);
        let label = Rect::new(x, y, self.u(100.0), line);
        self.text(label, TEXT, self.t.dim, Align::Left, "Extra vuln");
        let b = Rect::new(label.right(), y, w - label.w, line - self.u(2.0));
        let mut items = self.items(who, Field::ExtraVuln);
        items.retain(|i| i.not.is_none());
        let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        let at = items.iter().position(|i| i.on).unwrap_or(0);
        self.note("extra vuln", b);
        if let Some(n) = kit::stepper(self.p, self.ctx, b, &names, at) {
            let key = items[n.min(items.len() - 1)].key.clone();
            self.pick(who, Field::ExtraVuln, &key);
        }
        self.s.texts.push(names[at].to_owned());
        y += line + self.u(4.0);
        let label = Rect::new(x, y, self.u(100.0), line);
        self.text(label, TEXT, self.t.dim, Align::Left, "Your own");
        let custom = Rect::new(label.right(), y, w - label.w, line - self.u(2.0));
        self.own_debuffs_box(who, &rule, custom, "your own debuffs");
        y += line + self.u(6.0);
        let done = Rect::new(x + w - self.u(90.0), y, self.u(90.0), line);
        if self.button("debuffs done", done, "Done", Look::Plain) {
            self.s.popup = None;
        }
        if let Who::Monster(name) = who {
            if own {
                let back = Rect::new(x, y, self.u(160.0), line);
                if self.button("back to default", back, "Back to Default", Look::Plain) {
                    self.back_to_default(name);
                    self.s.popup = None;
                }
            }
        }
    }

    /// One debuff's switch.
    pub(super) fn debuff_check(
        &mut self,
        who: &Who,
        rule: &RuleView,
        (key, name, _, spell): &model::DebuffRow,
        r: Rect,
    ) {
        let on = rule.debuffs.iter().any(|d| d == key);
        let look = if on { Look::Lit } else { Look::Plain };
        let control = format!("debuff {name}");
        if self.ctx.over_quiet(&r) {
            self.tip(name, &[spell]);
        }
        if self.button(&control, r, name, look) {
            self.edit(who, |rule| model::flip_debuff(rule, key));
        }
    }

    fn forget_popup(&mut self, body: Rect, anchor: Rect, name: &str) {
        let r = self.place(body, anchor, self.u(380.0), self.u(150.0));
        let (x, w) = (r.x + self.u(12.0), r.w - self.u(24.0));
        let line = self.u(22.0);
        let mut y = r.y + self.u(10.0);
        let title = format!("Remove {name}?");
        self.text(
            Rect::new(x, y, w, line),
            TEXT,
            self.t.text,
            Align::Left,
            &title,
        );
        y += line + self.u(4.0);
        for words in [
            "What was observed of it (the Journal's record too)",
            "and your own rule for it are deleted.",
            "It comes back if you meet it again.",
        ] {
            self.text(
                Rect::new(x, y, w, line),
                SMALL,
                self.t.dim,
                Align::Left,
                words,
            );
            y += line - self.u(4.0);
        }
        y += self.u(8.0);
        let yes = Rect::new(x, y, self.u(110.0), self.u(28.0));
        let no = Rect::new(yes.right() + self.u(10.0), y, self.u(110.0), self.u(28.0));
        if self.button("confirm remove", yes, "Remove", Look::Danger) {
            self.forget(name);
            self.s.popup = None;
        }
        if self.button("cancel remove", no, "Cancel", Look::Plain) {
            self.s.popup = None;
        }
    }

    /// The box the player's own debuffs are typed into, comma separated.
    pub(super) fn own_debuffs_box(&mut self, who: &Who, rule: &RuleView, r: Rect, name: &str) {
        if self.ctx.over_quiet(&r) {
            self.tip("Your own debuffs", &[OWN_DEBUFFS_TIP]);
        }
        let shown = rule.custom_debuffs.join(", ");
        let colour = if shown.is_empty() {
            self.t.dim
        } else {
            self.t.accent
        };
        let words = if shown.is_empty() { "none" } else { &shown };
        if let Some(text) = self.typed(
            name,
            &format!("own debuffs {}", who.key()),
            r,
            words,
            colour,
            Align::Left,
        ) {
            let text = if text.trim().eq_ignore_ascii_case("none") {
                ""
            } else {
                &text
            };
            let list = model::own_debuffs_typed(text);
            self.edit(who, |r| r.custom_debuffs = list);
        }
    }

    fn reset_popup(&mut self, body: Rect, anchor: Rect) {
        let r = self.place(body, anchor, self.u(400.0), self.u(150.0));
        let (x, w) = (r.x + self.u(12.0), r.w - self.u(24.0));
        let line = self.u(22.0);
        let mut y = r.y + self.u(10.0);
        self.text(
            Rect::new(x, y, w, line),
            TEXT,
            self.t.text,
            Align::Left,
            "Reset every monster's stats?",
        );
        y += line + self.u(4.0);
        for words in [
            "Kills, time and XP per kill, blows and damage",
            "start again from nothing. Where each was met,",
            "its loot and your rules stay.",
        ] {
            self.text(
                Rect::new(x, y, w, line),
                SMALL,
                self.t.dim,
                Align::Left,
                words,
            );
            y += line - self.u(4.0);
        }
        y += self.u(8.0);
        let yes = Rect::new(x, y, self.u(110.0), self.u(28.0));
        let no = Rect::new(yes.right() + self.u(10.0), y, self.u(110.0), self.u(28.0));
        if self.button("confirm reset", yes, "Reset", Look::Danger) {
            self.asks.push(super::pen::Ask::ResetStats);
            self.s.popup = None;
        }
        if self.button("cancel reset", no, "Cancel", Look::Plain) {
            self.s.popup = None;
        }
    }

    /// Removes the monster `name`: what was observed of it and its own rule.
    pub(super) fn forget(&mut self, name: &str) {
        self.back_to_default(name);
        self.asks.push(super::pen::Ask::Forget(name.to_owned()));
        if matches!(&self.s.page, Page::Detail(Who::Monster(n)) if n == name) {
            self.s.page = Page::List;
        }
    }
}

/// A pet's elements: Auto, then the damage types, with `at` chosen.
fn pet_items(at: &str) -> Vec<Item> {
    model::DAMAGE
        .iter()
        .map(|(k, n)| Item {
            key: (*k).to_owned(),
            label: (*n).to_owned(),
            on: *k == at,
            not: None,
        })
        .collect()
}

/// The weapon a list's key names.
fn weapon_of(key: &str) -> WeaponPick {
    match key {
        "auto" => WeaponPick::Auto,
        k => k
            .strip_prefix("n:")
            .map_or(WeaponPick::Default, |n| WeaponPick::Named(n.to_owned())),
    }
}
