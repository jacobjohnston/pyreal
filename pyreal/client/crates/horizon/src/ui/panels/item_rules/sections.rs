//! The Items window's frame: Remove Missing and Add From Pack over the lists, then the Weapons,
//! Consumable Items and Mana sections, and the windows that keep the rest.

use super::model::{self, Group};
use super::pen::{Ask, Look, Pen, AMBER, SMALL, TEXT};
use super::{CarriedKind, ItemsAsk};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::WindowId;

/// A row's height and the gap under it.
const ROW: f32 = 30.0;
const GAP: f32 = 3.0;

/// Why RynthAi's stone tapping is greyed.
pub(super) const NO_TAPPING: &str = "Pyreal doesn't drain items into mana stones yet.";
/// Why a weapon's element can't be picked.
const ELEMENT_READ: &str =
    "Pyreal reads a weapon's element from the weapon itself, so there is nothing to pick.";

const REMOVE_MISSING_SAYS: [&str; 2] = [
    "Removes listed weapons the character no longer carries and consumables the packs no longer hold.",
    "The lists name items, so a new stack of the same name is used without a change.",
];
const ADD_FROM_PACK_SAYS: [&str; 1] =
    ["Adds every weapon carried, the one in hand first, and every healing kit, lockpick and pet essence not listed yet."];

impl Pen<'_, '_, '_, '_> {
    pub(super) fn frame(&mut self, body: Rect, in_world: bool) {
        if !in_world || !self.data.view.loaded {
            self.text(
                body,
                TEXT,
                self.t.dim,
                Align::Centre,
                "No character in the world.",
            );
            return;
        }
        self.escape();
        let covered = self.cover();
        let pad = self.u(10.0);
        let r = Rect::new(
            body.x + pad,
            body.y + pad,
            body.w - 2.0 * pad,
            body.h - 2.0 * pad,
        );
        let mut y = r.y;
        self.top(r, &mut y);
        let area = Rect::new(r.x, y, r.w, r.bottom() - y);
        let mut offset = self.s.scroll;
        kit::scroll(self.p, self.ctx, area, self.s.content, &mut offset);
        self.s.scroll = offset;
        let bar = if self.s.content > area.h {
            self.u(12.0)
        } else {
            0.0
        };
        self.p.list.push_clip(area);
        let occluded = self.ctx.input.occluders.len();
        let big = self.u(2000.0);
        self.ctx.input.occluders.extend([
            Rect::new(area.x, area.y - big, area.w, big),
            Rect::new(area.x, area.bottom(), area.w, big),
        ]);
        let inner = Rect::new(area.x, area.y, area.w - bar, area.h);
        let start = area.y - offset;
        let mut y = start;
        let mut picked = None;
        self.weapons(inner, &mut y);
        self.consumables(inner, &mut y, &mut picked);
        self.mana(inner, &mut y);
        self.elsewhere(inner, &mut y);
        self.s.content = y - start;
        self.ctx.input.occluders.truncate(occluded);
        self.p.list.pop_clip();
        self.uncover(covered);
        if let (Some(at), Some(anchor)) = (self.s.picking, picked) {
            let kind = self.data.view.consumables.get(at).map(|(_, k)| k.clone());
            match kind {
                Some(kind) => {
                    if let Some(key) = self.kind_list(body, anchor, &kind) {
                        let mut list = self.data.view.consumables.clone();
                        if key != kind {
                            list[at].1 = key.to_owned();
                            self.ask(ItemsAsk::Consumables(list));
                        }
                        self.s.picking = None;
                    }
                }
                None => self.s.picking = None,
            }
        } else if picked.is_none() {
            // Its row scrolled out of sight or went.
            self.s.picking = None;
            self.s.popup_rect = None;
        }
    }

    /// Remove Missing and Add From Pack, and what the last press did.
    fn top(&mut self, r: Rect, y: &mut f32) {
        let h = self.u(ROW);
        let w = self.u(170.0);
        let v = self.data.view.clone();
        let carried = &v.carried;
        let a = Rect::new(r.x, *y, w, h);
        if self.button_says("Remove Missing", a, "Remove Missing", &REMOVE_MISSING_SAYS) {
            let (weapons, consumables) =
                model::without_missing(&v.weapons, &v.consumables, carried, &self.data.pack);
            let gone = v.weapons.len() - weapons.len() + v.consumables.len() - consumables.len();
            self.s.said = Some(match gone {
                0 => "Every listed item is carried.".to_owned(),
                1 => "Removed 1 item no longer carried.".to_owned(),
                n => format!("Removed {n} items no longer carried."),
            });
            if weapons != v.weapons {
                self.ask(ItemsAsk::Weapons(weapons));
            }
            if consumables != v.consumables {
                self.ask(ItemsAsk::Consumables(consumables));
            }
        }
        let b = Rect::new(a.right() + self.u(8.0), *y, w, h);
        if self.button_says("Add From Pack", b, "Add From Pack", &ADD_FROM_PACK_SAYS) {
            let (weapons, consumables) =
                model::with_pack(&v.weapons, &v.consumables, carried, &self.data.pack);
            let added = weapons.len() - v.weapons.len() + consumables.len() - v.consumables.len();
            self.s.said = Some(match added {
                0 => "Nothing more in the packs to add.".to_owned(),
                1 => "Added 1 item from the packs.".to_owned(),
                n => format!("Added {n} items from the packs."),
            });
            if weapons != v.weapons {
                self.ask(ItemsAsk::Weapons(weapons));
            }
            if consumables != v.consumables {
                self.ask(ItemsAsk::Consumables(consumables));
            }
        }
        if let Some(said) = self.s.said.clone() {
            let note = Rect::new(b.right() + self.u(10.0), *y, r.right() - b.right(), h);
            self.text(note, SMALL, self.t.dim, Align::Left, &said);
        }
        *y += h + self.u(10.0);
    }

    /// A row's arrows and Del from the right of `row`; what was pressed: up, down, delete.
    fn row_ends(&mut self, name: &str, row: Rect, up: bool, down: bool) -> (bool, bool, bool, f32) {
        let side = self.u(28.0);
        let del = Rect::new(row.right() - self.u(48.0), row.y, self.u(48.0), row.h);
        let dn = Rect::new(del.x - self.u(4.0) - side, row.y, side, row.h);
        let upr = Rect::new(dn.x - self.u(3.0) - side, row.y, side, row.h);
        let first = "It is first of its kind already.";
        let last = "It is last of its kind already.";
        // The font has no arrow glyphs: the arrows are drawn.
        let pu = self.button(
            &format!("{name} up"),
            upr,
            "",
            if up { Look::Plain } else { Look::Greyed(first) },
        );
        let pd = self.button(
            &format!("{name} down"),
            dn,
            "",
            if down {
                Look::Plain
            } else {
                Look::Greyed(last)
            },
        );
        let (w, h) = (self.u(10.0), self.u(6.0));
        let mark = |r: Rect| Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
        let colour = |on: bool| if on { self.t.text } else { self.t.faint };
        let (cu, cd) = (colour(up), colour(down));
        kit::up_arrow(self.p, mark(upr), cu);
        kit::down_arrow(self.p, mark(dn), cd);
        let px = self.button(&format!("{name} delete"), del, "Del", Look::Danger);
        (pu, pd, px, upr.x)
    }

    fn weapons(&mut self, r: Rect, y: &mut f32) {
        let v = self.data.view.clone();
        self.heading(r.x, y, r.w, "Weapons");
        let h = self.u(ROW);
        if v.weapons.is_empty() {
            self.plain(
                r.x,
                y,
                r.w,
                self.t.dim,
                "No weapons listed: Auto picks from every weapon carried.",
            );
        } else {
            let groups: Vec<Group> = Group::ALL
                .into_iter()
                .filter(|g| {
                    v.weapons
                        .iter()
                        .any(|w| model::group_of(&v.carried, w) == *g)
                })
                .collect();
            // The caster Auto-Combat debuffs with: its own setting, else the list's first.
            let caster = v.caster.clone().or_else(|| {
                v.weapons
                    .iter()
                    .find(|w| model::group_of(&v.carried, w) == Group::Caster)
                    .cloned()
            });
            let shield = v
                .weapons
                .iter()
                .find(|w| model::group_of(&v.carried, w) == Group::Shield)
                .cloned();
            for g in &groups {
                let rows: Vec<usize> = (0..v.weapons.len())
                    .filter(|i| model::group_of(&v.carried, &v.weapons[*i]) == *g)
                    .collect();
                if groups.len() > 1 {
                    let words = format!("{}  {}", g.name(), rows.len());
                    self.plain(r.x, y, r.w, self.t.accent, &words);
                }
                for (k, &i) in rows.iter().enumerate() {
                    let name = v.weapons[i].clone();
                    let row = Rect::new(r.x, *y, r.w, h);
                    self.weapon_row(
                        row,
                        &name,
                        i,
                        (k > 0, k + 1 < rows.len()),
                        *g,
                        &caster,
                        &shield,
                    );
                    *y += h + self.u(GAP);
                }
            }
        }
        *y += self.u(4.0);
        self.add_selected_weapon(r, y);
        *y += self.u(12.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn weapon_row(
        &mut self,
        row: Rect,
        name: &str,
        i: usize,
        (up, down): (bool, bool),
        g: Group,
        caster: &Option<String>,
        shield: &Option<String>,
    ) {
        let v = self.data.view.clone();
        if i.is_multiple_of(2) {
            self.fill(row, 0x10FF_FFFF);
        }
        let key = format!("weapon {name}");
        let (pu, pd, px, left) = self.row_ends(&key, row, up, down);
        // No buff, on a shield only, as RynthAi shows it.
        let mut right = left - self.u(6.0);
        if g == Group::Shield {
            let never = v.no_buff.iter().any(|n| n.eq_ignore_ascii_case(name));
            let b = Rect::new(right - self.u(84.0), row.y, self.u(84.0), row.h);
            if let Some(on) = self.switch(
                &format!("{key} no buff"),
                b,
                never,
                "No buff",
                "Auto-Buff leaves this shield's buffs alone while on.",
            ) {
                self.ask(ItemsAsk::NoBuff(name.to_owned(), on));
            }
            right = b.x - self.u(6.0);
        }
        // The element, as the weapon says it.
        let element = model::carried(&v.carried, name).and_then(|c| c.element.clone());
        if !matches!(g, Group::Shield | Group::Missing) {
            let e = Rect::new(
                right - self.u(100.0),
                row.y + self.u(2.0),
                self.u(100.0),
                row.h - self.u(4.0),
            );
            let shown = element.as_deref().unwrap_or("Unknown");
            self.greyed(&format!("{key} element"), e, shown, ELEMENT_READ);
            right = e.x - self.u(6.0);
        }
        let missing = g == Group::Missing;
        let mut label = name.to_owned();
        if missing {
            label.push_str("  (missing)");
        }
        let mut notes: Vec<&str> = Vec::new();
        if v.weapon
            .as_deref()
            .is_some_and(|w| w.eq_ignore_ascii_case(name))
        {
            notes.push("default weapon");
        }
        if caster
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(name))
        {
            notes.push("debuffs");
        }
        if shield
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            notes.push("put on first");
        }
        let colour = if missing { AMBER } else { self.t.text };
        let name_r = Rect::new(
            row.x + self.u(6.0),
            row.y,
            right - row.x - self.u(6.0),
            row.h,
        );
        let style = self.style(TEXT, colour);
        let wide = self.p.measure(&style, &label).min(name_r.w);
        self.text(name_r, TEXT, colour, Align::Left, &label);
        if !notes.is_empty() && wide + self.u(12.0) < name_r.w {
            let n = Rect::new(
                name_r.x + wide + self.u(10.0),
                row.y,
                name_r.w - wide - self.u(10.0),
                row.h,
            );
            self.text(n, SMALL, self.t.dim, Align::Left, &notes.join(", "));
        }
        if missing && self.ctx.over_quiet(&name_r) {
            self.tip(
                name,
                &[
                    "The character no longer carries it.",
                    "Remove Missing drops it; Auto-Combat passes it over meanwhile.",
                ],
            );
        }
        let list = &v.weapons;
        if pu {
            if let Some(l) = model::moved(list, &v.carried, i, true) {
                self.ask(ItemsAsk::Weapons(l));
            }
        } else if pd {
            if let Some(l) = model::moved(list, &v.carried, i, false) {
                self.ask(ItemsAsk::Weapons(l));
            }
        } else if px {
            let mut l = list.clone();
            l.remove(i);
            self.ask(ItemsAsk::Weapons(l));
        }
    }

    fn add_selected_weapon(&mut self, r: Rect, y: &mut f32) {
        let v = self.data.view.clone();
        let h = self.u(ROW);
        let b = Rect::new(r.x, *y, self.u(220.0), h);
        let selected = self
            .data
            .selected
            .as_ref()
            .and_then(|(id, _)| v.carried.iter().find(|c| c.id == *id))
            .filter(|c| c.kind != CarriedKind::Essence)
            .cloned();
        let listed = selected
            .as_ref()
            .is_some_and(|c| model::in_pack(&v.weapons, &c.name));
        let look = match (&selected, listed) {
            (None, _) => {
                Look::Greyed("Select a weapon, wand or shield the character carries first.")
            }
            (Some(_), true) => Look::Greyed("The weapon selected is listed already."),
            (Some(_), false) => Look::Plain,
        };
        if self.button("Add Selected Weapon", b, "Add Selected Weapon", look) {
            if let Some(c) = selected {
                let mut l = v.weapons.clone();
                l.push(c.name);
                self.ask(ItemsAsk::Weapons(l));
            }
        }
        *y += h;
    }

    fn consumables(&mut self, r: Rect, y: &mut f32, picked: &mut Option<Rect>) {
        let v = self.data.view.clone();
        self.heading(r.x, y, r.w, "Consumable Items");
        let h = self.u(ROW);
        if v.consumables.is_empty() {
            self.plain(
                r.x,
                y,
                r.w,
                self.t.dim,
                "None listed: Auto-Heal uses any kit or potion carried.",
            );
        }
        let n = v.consumables.len();
        for (i, (name, kind)) in v.consumables.iter().enumerate() {
            let row = Rect::new(r.x, *y, r.w, h);
            if i % 2 == 0 {
                self.fill(row, 0x10FF_FFFF);
            }
            let key = format!("consumable {name}");
            let (pu, pd, px, left) = self.row_ends(&key, row, i > 0, i + 1 < n);
            let tb = Rect::new(
                left - self.u(6.0) - self.u(160.0),
                row.y + self.u(2.0),
                self.u(160.0),
                row.h - self.u(4.0),
            );
            if self.ctx.over_quiet(&tb) {
                self.tip(model::kind_name(kind), &[model::kind_says(kind)]);
            }
            if self.choice(
                &format!("{key} type"),
                tb,
                model::kind_name(kind),
                self.t.accent,
            ) {
                self.s.picking = if self.s.picking == Some(i) {
                    None
                } else {
                    Some(i)
                };
                self.s.popup_rect = None;
            }
            if self.s.picking == Some(i) {
                *picked = Some(tb);
            }
            let held =
                model::in_pack(&self.data.pack, name) || model::carried(&v.carried, name).is_some();
            let colour = if held { self.t.text } else { self.t.dim };
            let name_r = Rect::new(
                row.x + self.u(6.0),
                row.y,
                tb.x - row.x - self.u(12.0),
                row.h,
            );
            self.text(name_r, TEXT, colour, Align::Left, name);
            let mut list = v.consumables.clone();
            if pu {
                list.swap(i, i - 1);
                self.ask(ItemsAsk::Consumables(list));
            } else if pd {
                list.swap(i, i + 1);
                self.ask(ItemsAsk::Consumables(list));
            } else if px {
                list.remove(i);
                self.ask(ItemsAsk::Consumables(list));
            }
            *y += h + self.u(GAP);
        }
        *y += self.u(4.0);
        self.plain(
            r.x,
            y,
            r.w,
            self.t.dim,
            "Kits and potions go to Auto-Heal first; stones and charges to Recharge Items; essences to the pets.",
        );
        let b = Rect::new(r.x, *y, self.u(240.0), h);
        let selected = self.data.selected.clone().filter(|(id, n)| {
            !v.carried
                .iter()
                .any(|c| c.id == *id && c.kind != CarriedKind::Essence)
                && model::in_pack(&self.data.pack, n)
        });
        let listed = selected
            .as_ref()
            .is_some_and(|(_, n)| v.consumables.iter().any(|(c, _)| c.eq_ignore_ascii_case(n)));
        let look = match (&selected, listed) {
            (None, _) => Look::Greyed("Select an item in the packs first."),
            (Some(_), true) => Look::Greyed("The item selected is listed already."),
            (Some(_), false) => Look::Plain,
        };
        if self.button(
            "Add Selected Consumable",
            b,
            "Add Selected Consumable",
            look,
        ) {
            if let Some((_, name)) = selected {
                let mut list = v.consumables.clone();
                let kind = model::kind_of_name(&name).to_owned();
                list.push((name, kind));
                self.ask(ItemsAsk::Consumables(list));
            }
        }
        *y += h + self.u(12.0);
    }

    fn mana(&mut self, r: Rect, y: &mut f32) {
        let v = self.data.view.clone();
        self.heading(r.x, y, r.w, "Mana");
        let h = self.u(ROW);
        let label = if v.recharge {
            "Recharge Items: on"
        } else {
            "Recharge Items: off"
        };
        let b = Rect::new(r.x, *y, self.u(220.0), h);
        if let Some(on) = self.switch(
            "recharge items",
            b,
            v.recharge,
            label,
            "Auto-Buff refills worn items low on mana from the stones and charges listed, or any carried when none are.",
        ) {
            self.ask(ItemsAsk::Recharge(on));
        }
        *y += h + self.u(GAP);
        let lw = self.u(150.0);
        self.text(
            Rect::new(r.x, *y, lw, h),
            TEXT,
            self.t.dim,
            Align::Left,
            "Refill under",
        );
        let nb = Rect::new(r.x + lw, *y, self.u(130.0), h);
        if let Some(n) = self.number("refill under", nb, v.recharge_below, (1, 99)) {
            self.ask(ItemsAsk::RechargeBelow(n));
        }
        let unit = Rect::new(nb.right() + self.u(8.0), *y, r.right() - nb.right(), h);
        self.text(
            unit,
            SMALL,
            self.t.dim,
            Align::Left,
            "percent of an item's mana",
        );
        *y += h + self.u(8.0);
        // RynthAi's stone tapping: nothing behind it here.
        self.plain(
            r.x,
            y,
            r.w,
            self.t.dim,
            "Mana Stone Tapping, as RynthAi does it:",
        );
        for (name, label, value) in [
            ("enable tapping", "Enable tapping", "Off"),
            ("keep count", "Keep count", "5"),
            ("with macro off", "With macro off", "Off"),
            ("least max mana", "Least max mana", "100"),
        ] {
            self.text(
                Rect::new(r.x, *y, lw, h),
                TEXT,
                self.t.faint,
                Align::Left,
                label,
            );
            let g = Rect::new(r.x + lw, *y + self.u(2.0), self.u(130.0), h - self.u(4.0));
            self.greyed(name, g, value, NO_TAPPING);
            *y += h + self.u(GAP);
        }
        *y += self.u(10.0);
    }

    fn elsewhere(&mut self, r: Rect, y: &mut f32) {
        self.heading(r.x, y, r.w, "Kept in other windows");
        let h = self.u(ROW);
        let bw = self.u(170.0);
        let button = "Open Inventory";
        let b = Rect::new(r.x, *y, bw, h);
        if self.button(button, b, button, Look::Plain) {
            self.asks.push(Ask::Open(WindowId::Inventory));
        }
        let t = Rect::new(
            b.right() + self.u(10.0),
            *y,
            r.right() - b.right() - self.u(10.0),
            h,
        );
        self.text(
            t,
            SMALL,
            self.t.dim,
            Align::Left,
            "Keep and Junk marks on items are set in the Inventory.",
        );
        *y += h + self.u(GAP);
        self.plain(
            r.x,
            y,
            r.w,
            self.t.dim,
            "Auto-Buff chooses which buffs go on each item.",
        );
    }
}
