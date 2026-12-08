//! The DEFAULT page's Summons and Pull Away sections, RynthAi's pet and kite settings that every
//! rule shares, and the whole-number box they are typed into.

use super::super::automation::PetsAsk;
use super::pen::{Ask, Look, Pen, SMALL};
use super::popup::{Pop, Popup};
use super::{model, PetsView};
use crate::draw::Rect;
use crate::ui::paint::Align;

/// The most a pet's range or a pull goes, metres.
pub const MOST_METRES: u32 = 100;
/// The most monsters a summon waits for.
pub const MOST_MONSTERS: u32 = 50;
/// The least pull, as the engine keeps it.
pub const LEAST_PULL: u32 = 3;

/// What `a` changes in `v`, so the page shows it before the client's next word.
pub(super) fn apply(v: &mut PetsView, a: &PetsAsk) {
    match a {
        PetsAsk::Summon(b) => v.summon = *b,
        PetsAsk::Range(m) => v.range = *m,
        PetsAsk::Monsters(n) => v.monsters = *n,
        PetsAsk::Refill(b) => v.refill = *b,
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
        let side = self.u(28.0);
        let minus = Rect::new(r.x, r.y, side, r.h);
        let plus = Rect::new(r.right() - side, r.y, side, r.h);
        let field = Rect::new(
            minus.right() + self.u(3.0),
            r.y,
            r.w - 2.0 * side - self.u(6.0),
            r.h,
        );
        let mut out = None;
        if self.button(&format!("{name} down"), minus, "-", Look::Plain) {
            out = Some(value.saturating_sub(1).max(lo));
        }
        if self.button(&format!("{name} up"), plus, "+", Look::Plain) {
            out = Some((value + 1).min(hi));
        }
        if self.ctx.over_quiet(&field) {
            let says = format!("Type {lo} to {hi} and press Enter.");
            self.tip(name, &[&says]);
        }
        if let Some(text) = self.typed(
            name,
            name,
            field,
            &value.to_string(),
            self.t.accent,
            Align::Centre,
        ) {
            if let Ok(n) = text.trim().parse::<u32>() {
                out = Some(n.clamp(lo, hi));
            }
        }
        out.filter(|n| *n != value)
    }

    /// A switch, lit while on; the state it is turned to when pressed.
    fn switch(&mut self, name: &str, r: Rect, on: bool, label: &str, says: &str) -> Option<bool> {
        if self.ctx.over_quiet(&r) {
            self.tip(label, &[says]);
        }
        let look = if on { Look::Lit } else { Look::Plain };
        self.button(name, r, label, look).then_some(!on)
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
        let line = self.u(30.0);
        let b = self.labelled(Rect::new(r.x, *y, r.w, line), label);
        let b = Rect::new(b.x, b.y, self.u(130.0), b.h);
        let n = self.number(&label.to_lowercase(), b, value, range);
        let note = Rect::new(b.right() + self.u(8.0), *y, r.right() - b.right(), line);
        self.text(note, SMALL, self.t.dim, Align::Left, unit);
        *y += line;
        n
    }

    /// The Summons and Pull Away sections of the DEFAULT page, from `y` in `r`.
    pub(super) fn pets_and_kite(&mut self, r: Rect, mut y: f32) -> f32 {
        let v = self.data.facts.pets.clone();
        let line = self.u(30.0);
        let gap = self.u(4.0);
        let ask = |pen: &mut Self, a: Option<PetsAsk>| {
            if let Some(a) = a {
                pen.asks.push(Ask::Pets(a));
            }
        };
        self.heading(r.x, &mut y, r.w, "Summons");
        let half = (r.w - self.u(8.0)) / 2.0;
        let left = Rect::new(r.x, y, half, line - gap);
        let right = Rect::new(r.x + half + self.u(8.0), y, half, line - gap);
        let label = if v.summon {
            "Summon pets: on"
        } else {
            "Summon pets: off"
        };
        let a = self
            .switch(
                "summon pets",
                left,
                v.summon,
                label,
                "Summon a combat pet from an essence carried when enough monsters are near. \
                 Needs Summoning trained.",
            )
            .map(PetsAsk::Summon);
        ask(self, a);
        let label = if v.refill {
            "Refill essences: on"
        } else {
            "Refill essences: off"
        };
        let a = self
            .switch(
                "refill essences",
                right,
                v.refill,
                label,
                "Fill an empty essence with an Encapsulated Spirit carried.",
            )
            .map(PetsAsk::Refill);
        ask(self, a);
        y += line;
        let a = self
            .number_line(
                &mut y,
                r,
                ("Pet range", "metres from you"),
                v.range,
                (1, MOST_METRES),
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
        let b = Rect::new(b.x, b.y, self.u(200.0), b.h);
        let element = v
            .element
            .as_deref()
            .map_or("By its weakness", |k| model::named(&model::DAMAGE, k));
        let colour = if v.element.is_some() {
            self.t.accent
        } else {
            self.t.dim
        };
        if self.choice("pet element", b, element, colour) {
            self.open(Popup::new(Pop::PetElement, b));
        }
        y += line;
        let carried = if v.essences.is_empty() {
            "No combat essence is carried.".to_owned()
        } else {
            format!("Carried: {}", v.essences.join(", "))
        };
        self.plain(r.x, &mut y, r.w, self.t.dim, &carried);
        y += self.u(6.0);
        self.heading(r.x, &mut y, r.w, "Pull away");
        let a = self
            .number_line(
                &mut y,
                r,
                ("Pull", "metres from where it stood"),
                v.kite_metres,
                (LEAST_PULL, MOST_METRES),
            )
            .map(PetsAsk::KiteMetres);
        ask(self, a);
        let label = if v.kite_tag_first {
            "Tag it first: on"
        } else {
            "Tag it first: off"
        };
        let tag = Rect::new(r.x, y, half, line - gap);
        let a = self
            .switch(
                "tag first",
                tag,
                v.kite_tag_first,
                label,
                "Land a hit before running, so it follows; off, run at once.",
            )
            .map(PetsAsk::KiteTagFirst);
        ask(self, a);
        y += line;
        self.plain(
            r.x,
            &mut y,
            r.w,
            self.t.dim,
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
            return "Summoning is on, but no combat essence is carried.".to_owned();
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
        format!("A pet of {element} when {many} within {} metres.", v.range)
    }
}
