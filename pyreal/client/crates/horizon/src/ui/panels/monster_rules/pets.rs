//! The DEFAULT page's Summons and Pull Away sections, RynthAi's pet and kite settings that every
//! rule shares, and the whole-number box they are typed into.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::ui::Face;

use super::super::automation::PetsAsk;
use super::pen::{Ask, Pen, CONTROL, LINE};
use super::popup::{Pop, Popup};
use super::{model, PetsView};
use crate::draw::Rect;
use crate::ui::paint::Align;

/// The most a pull goes, metres.
pub const MOST_METRES: u32 = 100;
/// The most a pet's range goes, metres, as RynthAi keeps it.
pub const MOST_PET_METRES: u32 = 50;
/// The most monsters a summon waits for, as RynthAi keeps it.
pub const MOST_MONSTERS: u32 = 20;
/// The least pull, as the engine keeps it.
pub const LEAST_PULL: u32 = 3;

/// What `a` changes in `v`, so the page shows it before the client's next word.
pub(in crate::ui::panels) fn apply(v: &mut PetsView, a: &PetsAsk) {
    match a {
        PetsAsk::Summon(b) => v.summon = *b,
        PetsAsk::Range(m) => v.range = *m,
        PetsAsk::Monsters(n) => v.monsters = *n,
        PetsAsk::Refill(b) => v.refill = *b,
        // The Items window's Pets drawer shows it.
        PetsAsk::RefillAt(_) => {}
        PetsAsk::Element(e) => v.element.clone_from(e),
        PetsAsk::KiteMetres(m) => v.kite_metres = *m,
        PetsAsk::KiteTagFirst(b) => v.kite_tag_first = *b,
    }
}

impl Pen<'_, '_, '_, '_> {
    /// A whole number from `lo` to `hi`: minus, the box it is typed into, plus. The number to
    /// set, on the frame it changes.
    pub(super) fn number(
        &mut self,
        name: &str,
        r: Rect,
        value: u32,
        (lo, hi): (u32, u32),
    ) -> Option<u32> {
        let names = [format!("{name} down"), format!("{name} up")];
        let (field, step) = flat::plus_minus(
            &mut self.ui,
            [names[0].as_str(), names[1].as_str()],
            r,
            [Look::Plain, Look::Plain],
        );
        let mut out = match step {
            -1 => Some(value.saturating_sub(1).max(lo)),
            1 => Some((value + 1).min(hi)),
            _ => None,
        };
        if self.ui.ctx.over_quiet(&field) {
            let says = format!("Type {lo} to {hi} and press Enter.");
            self.tip(name, &[&says]);
        }
        if let Some(text) = self.typed(name, name, field, &value.to_string(), true, true) {
            if let Ok(n) = text.trim().parse::<u32>() {
                out = Some(n.clamp(lo, hi));
            }
        }
        out.filter(|n| *n != value)
    }

    /// A check box, ticked while on; the state it is turned to when pressed.
    fn switch(&mut self, name: &str, r: Rect, on: bool, label: &str, says: &str) -> Option<bool> {
        if self.ui.ctx.over_quiet(&r) {
            self.tip(label, &[says]);
        }
        self.s.texts.push(label.to_owned());
        flat::check(&mut self.ui, name, r, label, on, Look::Plain)
    }

    /// A number's line: its label, its box and what it counts.
    fn number_line(
        &mut self,
        y: &mut f32,
        r: Rect,
        (label, unit): (&str, &str),
        value: u32,
        range: (u32, u32),
    ) -> Option<u32> {
        let line = self.u(LINE);
        let b = self.labelled(Rect::new(r.x, *y, r.w, line), label);
        let b = Rect::new(b.x, b.y, self.u(110.0), b.h);
        let n = self.number(&label.to_lowercase(), b, value, range);
        let note = Rect::new(b.right() + self.u(8.0), *y, r.right() - b.right(), line);
        let dim = self.ui.t.dim;
        self.text(note, Face::Narrow10, dim, Align::Left, unit);
        *y += line;
        n
    }

    /// The Summons and Pull Away sections of the DEFAULT page, from `y` in `r`.
    pub(super) fn pets_and_kite(&mut self, r: Rect, mut y: f32) -> f32 {
        let v = self.data.facts.pets.clone();
        let line = self.u(LINE);
        let t = self.ui.t;
        let ask = |pen: &mut Self, a: Option<PetsAsk>| {
            if let Some(a) = a {
                pen.asks.push(Ask::Pets(a));
            }
        };
        self.heading(r.x, &mut y, r.w, "Summons");
        let half = (r.w - self.u(8.0)) / 2.0;
        let h = self.u(CONTROL);
        let left = Rect::new(r.x, y + (line - h) / 2.0, half, h);
        let right = Rect::new(r.x + half + self.u(8.0), left.y, half, h);
        let a = self
            .switch(
                "summon pets",
                left,
                v.summon,
                "Summon pets",
                "Summon a combat pet from an essence carried when enough monsters are near. \
                 Needs Summoning trained.",
            )
            .map(PetsAsk::Summon);
        ask(self, a);
        let a = self
            .switch(
                "refill essences",
                right,
                v.refill,
                "Refill essences",
                "Fill an empty essence with an Encapsulated Spirit carried.",
            )
            .map(PetsAsk::Refill);
        ask(self, a);
        y += line;
        let a = self
            .number_line(
                &mut y,
                r,
                ("Pet range", "meters from you"),
                v.range,
                (1, MOST_PET_METRES),
            )
            .map(PetsAsk::Range);
        ask(self, a);
        let a = self
            .number_line(
                &mut y,
                r,
                ("Monsters", "near at once"),
                v.monsters,
                (1, MOST_MONSTERS),
            )
            .map(PetsAsk::Monsters);
        ask(self, a);
        let b = self.labelled(Rect::new(r.x, y, r.w, line), "Element");
        let b = Rect::new(b.x, b.y, self.u(180.0), b.h);
        let element = v
            .element
            .as_deref()
            .map_or("By its weakness", |k| model::named(&model::DAMAGE, k));
        if self.choice("pet element", b, element, v.element.is_some()) {
            self.open(Popup::new(Pop::PetElement, b));
        }
        y += line;
        let carried = if v.essences.is_empty() {
            "No essence on the Items list is carried, so no pet is summoned.".to_owned()
        } else {
            format!("Carried: {}", v.essences.join(", "))
        };
        self.plain(r.x, &mut y, r.w, t.dim, &carried);
        y += self.u(8.0);
        self.heading(r.x, &mut y, r.w, "Pull away");
        let a = self
            .number_line(
                &mut y,
                r,
                ("Pull", "meters from where it stood"),
                v.kite_metres,
                (LEAST_PULL, MOST_METRES),
            )
            .map(PetsAsk::KiteMetres);
        ask(self, a);
        let tag = Rect::new(r.x, y + (line - h) / 2.0, half, h);
        let a = self
            .switch(
                "tag first",
                tag,
                v.kite_tag_first,
                "Tag it first",
                "Land a hit before running, so it follows; off, run at once.",
            )
            .map(PetsAsk::KiteTagFirst);
        ask(self, a);
        y += line;
        self.plain(
            r.x,
            &mut y,
            r.w,
            t.dim,
            "A rule's Kite chooses which monsters are pulled away.",
        );
        y
    }

    /// What summoning does against the monster `name`, in a line.
    pub(super) fn summons_line(&self, name: &str) -> String {
        let v = &self.data.facts.pets;
        if !v.summon {
            return "Summoning is off: DEFAULT's Summons turns it on.".to_owned();
        }
        if v.essences.is_empty() {
            return "Summoning is on, but no essence on the Items list is carried.".to_owned();
        }
        let rule = model::fought(&self.rules, name);
        let element = rule
            .pet_damage
            .as_deref()
            .or(v.element.as_deref())
            .map_or("the element it is weakest to", |k| {
                model::named(&model::DAMAGE, k)
            });
        let many = if v.monsters == 1 {
            "a monster is".to_owned()
        } else {
            format!("{} monsters are", v.monsters)
        };
        format!("A pet of {element} when {many} within {} meters.", v.range)
    }
}
