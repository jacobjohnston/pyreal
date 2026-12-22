//! The Items window's frame: Remove Missing and Add From Pack over the lists, then the Weapons,
//! Consumable Items and Mana sections, and the windows that keep the rest.

use pyreal_rynthai_panel::flat::{self, Look, RowMark, CONTROL_H};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Face;

use super::model::{self, Group};
use super::pen::{Ask, Pen};
use super::{CarriedKind, ItemsAsk};
use crate::draw::Rect;
use crate::ui::panels::WindowId;

/// A list row's height, its keys' size, and a table head's or group line's height.
const ROW: f32 = 22.0;
const KEY: (f32, f32) = (22.0, 20.0);
const HEAD: f32 = 18.0;
/// The space between sections.
const SECTION_GAP: f32 = 12.0;
/// The column at a weapon row's right end that holds a shield's No buff key.
const ELEMENT_W: f32 = 84.0;
/// The type column's width.
const TYPE_W: f32 = 124.0;

const REMOVE_MISSING_SAYS: &str = "Remove Missing\nRemoves listed weapons the character no longer carries and consumables the packs no longer hold.\nThe lists name items, so a new stack of the same name is used without a change.";
const ADD_FROM_PACK_SAYS: &str = "Add From Pack\nAdd usable weapons, starting with the equipped weapon, followed by unlisted healing kits, lockpicks and pet essences. Pyreal explains why it skips unusable items, such as weapons that require an untrained skill.";

impl Pen<'_, '_, '_, '_> {
    pub(super) fn frame(&mut self, body: Rect, in_world: bool) {
        if !in_world || !self.data.view.loaded {
            let words = "No character in the world.";
            let style = self.ui.style(Face::Narrow11, self.ui.t.dim, 0.0);
            let w = self.ui.measure(&style, words);
            self.ui
                .text(style, body.x + (body.w - w) / 2.0, body.y, body.h, words);
            return;
        }
        self.escape();
        self.appraise_pets();
        let covered = self.cover();
        let mut y = body.y;
        self.top(body, &mut y);
        let area = Rect::new(body.x, y, body.w, body.bottom() - y);
        // The Character menu's Pets and /ra pets scroll to the Pets section.
        if let (true, Some(top)) = (self.s.show_pets, self.s.pets_top) {
            self.s.show_pets = false;
            self.s.scroll = top;
        }
        let mut offset = self.s.scroll;
        let bar = flat::scroll(
            &mut self.ui,
            "items scroll",
            area,
            self.s.content,
            &mut offset,
        );
        self.s.scroll = offset;
        // What was queued goes out before the lists' clip.
        self.ui.flush_text();
        self.ui.p.list.push_clip(area);
        let occluded = self.ui.ctx.input.occluders.len();
        let big = self.u(2000.0);
        self.ui.ctx.input.occluders.extend([
            Rect::new(area.x, area.y - big, area.w, big),
            Rect::new(area.x, area.bottom(), area.w, big),
        ]);
        let inner = Rect::new(area.x, area.y, area.w - bar, area.h);
        let start = area.y - offset;
        let mut y = start;
        let mut picked = None;
        self.weapons(inner, &mut y);
        self.consumables(inner, &mut y, &mut picked);
        self.s.pets_top = None;
        let pet_anchor = self
            .pets(inner, &mut y)
            .filter(|_| self.s.pet_popup.is_some());
        self.s.pets_top = self.s.pets_top.map(|top| top - start);
        self.mana(inner, &mut y);
        self.elsewhere(inner, &mut y);
        self.s.content = y - start;
        self.ui.flush_text();
        self.ui.ctx.input.occluders.truncate(occluded);
        self.ui.p.list.pop_clip();
        self.uncover(covered);
        match pet_anchor {
            Some(anchor) => self.pet_popup(body, anchor),
            // Its control scrolled out of sight or went.
            None => self.s.pet_popup = None,
        }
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
        } else if picked.is_none() && self.s.pet_popup.is_none() {
            // Its row scrolled out of sight or went.
            self.s.picking = None;
            self.s.popup_rect = None;
        }
    }

    /// Remove Missing and Add From Pack, and what the last press did.
    fn top(&mut self, r: Rect, y: &mut f32) {
        let h = self.u(CONTROL_H);
        let w = self.u(116.0);
        let v = self.data.view.clone();
        let carried = &v.carried;
        let a = Rect::new(r.x, *y, w, h);
        if flat::key_tip(
            &mut self.ui,
            "Remove Missing",
            a,
            "Remove Missing",
            Look::Plain,
            REMOVE_MISSING_SAYS,
        ) {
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
        let b = Rect::new(a.right() + self.u(6.0), *y, w, h);
        if flat::key_tip(
            &mut self.ui,
            "Add From Pack",
            b,
            "Add From Pack",
            Look::Plain,
            ADD_FROM_PACK_SAYS,
        ) {
            let (weapons, consumables, left_out) = model::with_pack(
                &v.weapons,
                &v.consumables,
                carried,
                &self.data.pack,
                &v.unusable,
            );
            let added = weapons.len() - v.weapons.len() + consumables.len() - v.consumables.len();
            self.s.said = Some(model::from_pack_said(added, &left_out));
            if weapons != v.weapons {
                self.ask(ItemsAsk::Weapons(weapons));
            }
            if consumables != v.consumables {
                self.ask(ItemsAsk::Consumables(consumables));
            }
        }
        if let Some(said) = self.s.said.clone() {
            let x = b.right() + self.u(10.0);
            let note = Rect::new(x, *y, r.right() - x, h);
            let dim = self.ui.t.dim;
            self.words(note, Face::Narrow10, dim, &said);
        }
        *y += h + self.u(10.0);
    }

    /// Where a row's arrows and delete key start, from the right of `r`.
    fn ends_x(&self, r: Rect) -> f32 {
        r.right() - 3.0 * self.u(KEY.0) - 2.0 * self.u(2.0)
    }

    /// A row's Move Up, Move Down and Remove keys at the right of `row`; what was pressed.
    fn row_ends(&mut self, name: &str, row: Rect, up: bool, down: bool) -> (bool, bool, bool) {
        let (w, h) = (self.u(KEY.0), self.u(KEY.1));
        let ky = (row.y + (row.h - h) / 2.0).round();
        let del = Rect::new(row.right() - w, ky, w, h);
        let dn = Rect::new(del.x - self.u(2.0) - w, ky, w, h);
        let upr = Rect::new(dn.x - self.u(2.0) - w, ky, w, h);
        let first = "It is first of its kind already.";
        let last = "It is last of its kind already.";
        let pu = self.row_key(
            &format!("{name} up"),
            upr,
            Glyph::CaretUp,
            if up { Look::Plain } else { Look::Off(first) },
            "Move Up",
        );
        let pd = self.row_key(
            &format!("{name} down"),
            dn,
            Glyph::CaretDown,
            if down { Look::Plain } else { Look::Off(last) },
            "Move Down",
        );
        let px = self.row_key(
            &format!("{name} delete"),
            del,
            Glyph::X,
            Look::Danger,
            "Remove\nTakes it off the list.",
        );
        (pu, pd, px)
    }

    fn weapons(&mut self, r: Rect, y: &mut f32) {
        let v = self.data.view.clone();
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Weapons");
        if v.weapons.is_empty() {
            self.plain(
                r.x,
                y,
                r.w,
                "No weapons listed: Auto picks from every weapon carried.",
            );
        } else {
            let element_x = self.ends_x(r) - self.u(10.0) - self.u(ELEMENT_W);
            let head = Rect::new(r.x, *y, r.w, self.u(HEAD));
            let x = r.x + self.u(8.0);
            flat::table_head(&mut self.ui, head, &[("Weapon", x)]);
            *y += head.h;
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
            let mut shade = 0;
            for g in &groups {
                let rows: Vec<usize> = (0..v.weapons.len())
                    .filter(|i| model::group_of(&v.carried, &v.weapons[*i]) == *g)
                    .collect();
                if groups.len() > 1 {
                    self.group_line(r, y, g.name(), rows.len());
                }
                for (k, &i) in rows.iter().enumerate() {
                    let name = v.weapons[i].clone();
                    let row = Rect::new(r.x, *y, r.w, self.u(ROW));
                    flat::table_row(&mut self.ui, row, shade, RowMark::default());
                    shade += 1;
                    self.weapon_row(
                        row,
                        element_x,
                        &name,
                        i,
                        (k > 0, k + 1 < rows.len()),
                        *g,
                        &caster,
                        &shield,
                    );
                    *y += row.h;
                }
            }
        }
        *y += self.u(6.0);
        self.add_selected_weapon(r, y);
        *y += self.u(SECTION_GAP);
    }

    /// A group's name in small capitals and how many it holds, over its rows.
    fn group_line(&mut self, r: Rect, y: &mut f32, name: &str, n: usize) {
        let h = self.u(HEAD);
        let t = self.ui.t;
        let x = r.x + self.u(8.0);
        let top = *y + self.u(2.0);
        let w = flat::label(&mut self.ui, x, top, h, name, t.dim);
        let style = self.ui.style(Face::Dash9, t.faint, 0.0);
        let at = x + w + self.u(6.0);
        self.ui.text(style, at, top, h, &n.to_string());
        *y += h + self.u(2.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn weapon_row(
        &mut self,
        row: Rect,
        element_x: f32,
        name: &str,
        i: usize,
        (up, down): (bool, bool),
        g: Group,
        caster: &Option<String>,
        shield: &Option<String>,
    ) {
        let v = self.data.view.clone();
        let t = self.ui.t;
        let key = format!("weapon {name}");
        let (pu, pd, px) = self.row_ends(&key, row, up, down);
        let cell = Rect::new(element_x, row.y, self.u(ELEMENT_W), row.h);
        if g == Group::Shield {
            // No buff, on a shield only, as RynthAi shows it.
            let never = v.no_buff.iter().any(|n| n.eq_ignore_ascii_case(name));
            let kh = self.u(KEY.1);
            let b = Rect::new(cell.x, (row.y + (row.h - kh) / 2.0).round(), cell.w, kh);
            if flat::key_tip(
                &mut self.ui,
                &format!("{key} no buff"),
                b,
                "No buff",
                if never { Look::Lit } else { Look::Plain },
                "No buff\nAuto-Buff leaves this shield's buffs alone while on.",
            ) {
                self.ask(ItemsAsk::NoBuff(name.to_owned(), !never));
            }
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
        let colour = if missing { t.hi } else { t.text };
        let x = row.x + self.u(8.0);
        let name_r = Rect::new(x, row.y, element_x - x - self.u(8.0), row.h);
        let wide = self.words(name_r, Face::Narrow11, colour, &label);
        if !notes.is_empty() && wide + self.u(12.0) < name_r.w {
            let gap = self.u(8.0);
            let n = Rect::new(name_r.x + wide + gap, row.y, name_r.w - wide - gap, row.h);
            self.words(n, Face::Narrow10, t.dim, &notes.join(", "));
        }
        if missing && self.ui.ctx.over_quiet(&name_r) {
            self.ui.tip(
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
        let h = self.u(CONTROL_H);
        let b = Rect::new(r.x, *y, self.u(150.0), h);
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
            (None, _) => Look::Off("Select a weapon, wand or shield the character carries first."),
            (Some(_), true) => Look::Off("The weapon selected is listed already."),
            (Some(_), false) => Look::Plain,
        };
        let name = "Add Selected Weapon";
        if flat::key(&mut self.ui, name, b, name, look) {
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
        let t = self.ui.t;
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Consumable Items");
        let type_x = self.ends_x(r) - self.u(10.0) - self.u(TYPE_W);
        if v.consumables.is_empty() {
            self.plain(
                r.x,
                y,
                r.w,
                "None listed: Auto-Heal uses any kit or potion carried.",
            );
        } else {
            let head = Rect::new(r.x, *y, r.w, self.u(HEAD));
            let x = r.x + self.u(8.0);
            flat::table_head(&mut self.ui, head, &[("Item", x), ("Type", type_x)]);
            *y += head.h;
        }
        let n = v.consumables.len();
        for (i, (name, kind)) in v.consumables.iter().enumerate() {
            let row = Rect::new(r.x, *y, r.w, self.u(ROW));
            flat::table_row(&mut self.ui, row, i, RowMark::default());
            let key = format!("consumable {name}");
            let (pu, pd, px) = self.row_ends(&key, row, i > 0, i + 1 < n);
            let kh = self.u(KEY.1);
            let tb = Rect::new(
                type_x,
                (row.y + (row.h - kh) / 2.0).round(),
                self.u(TYPE_W),
                kh,
            );
            let open = self.s.picking == Some(i);
            if !open && self.ui.ctx.over_quiet(&tb) {
                self.ui
                    .tip(model::kind_name(kind), &[model::kind_says(kind)]);
            }
            if flat::dropdown(
                &mut self.ui,
                &format!("{key} type"),
                tb,
                model::kind_name(kind),
                if open { Look::Lit } else { Look::Plain },
            ) {
                self.s.picking = if open { None } else { Some(i) };
                self.s.popup_rect = None;
            }
            if self.s.picking == Some(i) {
                *picked = Some(tb);
            }
            let held =
                model::in_pack(&self.data.pack, name) || model::carried(&v.carried, name).is_some();
            let colour = if held { t.text } else { t.dim };
            let x = row.x + self.u(8.0);
            let name_r = Rect::new(x, row.y, type_x - x - self.u(8.0), row.h);
            self.words(name_r, Face::Narrow11, colour, name);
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
            *y += row.h;
        }
        *y += self.u(4.0);
        self.plain(
            r.x,
            y,
            r.w,
            "Kits and potions go to Auto-Heal first; stones and charges to Recharge Items; essences to the pets.",
        );
        *y += self.u(4.0);
        let h = self.u(CONTROL_H);
        let b = Rect::new(r.x, *y, self.u(170.0), h);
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
            (None, _) => Look::Off("Select an item in the packs first."),
            (Some(_), true) => Look::Off("The item selected is listed already."),
            (Some(_), false) => Look::Plain,
        };
        let button = "Add Selected Consumable";
        if flat::key(&mut self.ui, button, b, button, look) {
            if let Some((_, name)) = selected {
                let mut list = v.consumables.clone();
                let kind = model::kind_of_name(&name).to_owned();
                list.push((name, kind));
                self.ask(ItemsAsk::Consumables(list));
            }
        }
        *y += h + self.u(SECTION_GAP);
    }

    fn mana(&mut self, r: Rect, y: &mut f32) {
        let v = self.data.view.clone();
        let t = self.ui.t;
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Mana");
        let h = self.u(CONTROL_H);
        let b = Rect::new(r.x, *y, self.u(220.0), h);
        let says = "Recharge Items\nAuto-Buff refills worn items low on mana from the stones and charges listed, or any carried when none are.";
        if self.ui.ctx.over_quiet(&b) {
            self.ui.tip_text(says);
        }
        if let Some(on) = flat::check(
            &mut self.ui,
            "recharge items",
            b,
            "Recharge Items",
            v.recharge,
            Look::Plain,
        ) {
            self.ask(ItemsAsk::Recharge(on));
        }
        *y += h + self.u(4.0);
        let lw = self.u(110.0);
        self.words(
            Rect::new(r.x, *y, lw, h),
            Face::Narrow11,
            t.dim,
            "Refill under",
        );
        let nb = Rect::new(r.x + lw, *y, self.u(110.0), h);
        if let Some(n) = self.number(
            "refill under",
            "Refill under",
            nb,
            v.recharge_below,
            (1, 99),
        ) {
            self.ask(ItemsAsk::RechargeBelow(n));
        }
        let x = nb.right() + self.u(8.0);
        self.words(
            Rect::new(x, *y, r.right() - x, h),
            Face::Narrow10,
            t.dim,
            "percent of an item's mana",
        );
        *y += h + self.u(10.0);
        self.tapping(r, y);
        *y += self.u(SECTION_GAP);
    }

    /// RynthAi's Mana Stone Tapping, the Rynth looter's settings (the Settings window's Looting
    /// rows set the same ones).
    fn tapping(&mut self, r: Rect, y: &mut f32) {
        let tap = self.data.tapping;
        let t = self.ui.t;
        let lh = self.u(HEAD);
        flat::label(&mut self.ui, r.x, *y, lh, "Mana stone tapping", t.dim);
        *y += lh + self.u(4.0);
        let ink = if tap.held.is_some() { t.faint } else { t.dim };
        let h = self.u(CONTROL_H);
        let look = tap.held.map_or(Look::Plain, Look::Off);
        let b = Rect::new(r.x, *y, self.u(150.0), h);
        if tap.held.is_none() && self.ui.ctx.over_quiet(&b) {
            self.ui.tip_text("Enable tapping\nWhile you carry an empty mana stone, the Rynth looter takes an item no rule wants\nthat holds enough mana, and drains it into the stone. Draining destroys the item.\nOnly an item taken from a corpse you or a fellow killed, or a chest, is ever drained,\nand never anything you have worn or wielded.");
        }
        if let Some(on) = flat::check(
            &mut self.ui,
            "enable tapping",
            b,
            "Enable tapping",
            tap.on,
            look,
        ) {
            self.ask_knob(
                "rynth.mana_tapping",
                if on { "yes" } else { "no" }.to_owned(),
            );
        }
        let lw = self.u(90.0);
        let x = b.right() + self.u(12.0);
        self.words(Rect::new(x, *y, lw, h), Face::Narrow11, ink, "Keep count");
        let nb = Rect::new(x + lw, *y, self.u(110.0), h);
        if tap.held.is_none() {
            if let Some(n) = self.number("keep count", "Keep count", nb, tap.keep, (0, 999)) {
                self.ask_knob("rynth.mana_stones_keep", n.to_string());
            }
        } else {
            self.held_number(nb, tap.keep);
        }
        *y += h + self.u(4.0);
        let b = Rect::new(r.x, *y, self.u(150.0), h);
        if tap.held.is_none() && self.ui.ctx.over_quiet(&b) {
            self.ui.tip_text(
                "With macro off
With Auto-Loot off, an item the Rynth looter took to drain is still drained
into an empty stone. Nothing else in your pack is ever drained.",
            );
        }
        if let Some(on) = flat::check(
            &mut self.ui,
            "with macro off",
            b,
            "With macro off",
            tap.macro_off,
            look,
        ) {
            self.ask_knob(
                "rynth.mana_tap_macro_off",
                if on { "yes" } else { "no" }.to_owned(),
            );
        }
        *y += h + self.u(4.0);
        if !tap.on {
            return;
        }
        let lw = self.u(150.0);
        self.words(
            Rect::new(r.x, *y, lw, h),
            Face::Narrow11,
            ink,
            "Least mana to drain",
        );
        let nb = Rect::new(r.x + lw, *y, self.u(110.0), h);
        if tap.held.is_none() {
            if let Some(n) = self.number(
                "least mana",
                "Least mana to drain",
                nb,
                tap.least,
                (0, 1_000_000),
            ) {
                self.ask_knob("rynth.mana_tap_min", n.to_string());
            }
        } else {
            self.held_number(nb, tap.least);
        }
        *y += h + self.u(4.0);
    }

    /// A number that can't be set now, where [`Pen::number`] would draw its box.
    fn held_number(&mut self, r: Rect, value: u32) {
        let gap = self.u(2.0);
        let f = Rect::new(r.x + r.h + gap, r.y, r.w - 2.0 * (r.h + gap), r.h);
        flat::field(
            &mut self.ui,
            f,
            &value.to_string(),
            true,
            true,
            false,
            false,
        );
    }

    fn elsewhere(&mut self, r: Rect, y: &mut f32) {
        let t = self.ui.t;
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Kept in other windows");
        let h = self.u(CONTROL_H);
        let button = "Open Inventory";
        let b = Rect::new(r.x, *y, self.u(120.0), h);
        if flat::key(&mut self.ui, button, b, button, Look::Plain) {
            self.asks.push(Ask::Open(WindowId::Inventory));
        }
        let x = b.right() + self.u(10.0);
        self.words(
            Rect::new(x, *y, r.right() - x, h),
            Face::Narrow10,
            t.dim,
            "Keep and Junk marks on items are set in the Inventory.",
        );
        *y += h + self.u(4.0);
        self.plain(
            r.x,
            y,
            r.w,
            "Auto-Buff chooses which buffs go on each item.",
        );
    }
}
