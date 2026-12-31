//! The Mule page: a search built from boxes, what the mule's window shows, and who else may use
//! the mule.

use super::{commas, empty, table, Ui, BUTTON_ROW, ROW};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::jawntide::filters::{
    Choice, Number, Search, Spell, CLEAR, COMPARISONS, DAMAGE, IMBUES, NUMBERS, SKILLS, SLOTS,
    TYPES, WEAPONS,
};
use crate::ui::panels::servers::jawntide::mule::{
    components_command, guest_command, page_command, Shown, GEM, GUESTS,
};
use crate::ui::panels::servers::jawntide::JawnTide;
use crate::ui::panels::servers::shell::{inside, View, GOLD, GREEN, RED};

/// The boxes' numbers: the dropdowns', then the text boxes'.
const LIST: u32 = 0x0D59_0100;
const FIELD: u32 = 0x0D59_0200;
/// The most spells, and the most numbers, one search takes here.
const LINES: usize = 3;
const STEP: f32 = 29.0;
const FIELD_H: f32 = 24.0;

/// The place in a list that starts with Any of the choice at `at` in its table, and back.
fn listed(at: Option<usize>) -> usize {
    at.map_or(0, |i| i + 1)
}

/// The dropdown of a filter's choices, Any first.
fn choose(
    v: &mut View<'_, '_, '_>,
    ui: &mut Ui,
    id: u32,
    r: Rect,
    table: &'static [Choice],
    chosen: &mut Option<usize>,
) {
    let names: Vec<&'static str> = std::iter::once("Any")
        .chain(table.iter().map(|c| c.0))
        .collect();
    if let Some(i) = ui.lists.choice(v, id, r, &names, listed(*chosen)) {
        *chosen = i.checked_sub(1);
    }
}

impl JawnTide {
    pub(in super::super) fn mule_page(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let lists = self.ui.lists.begin(v);
        let title = if self.mule.open {
            "Search Your Mule"
        } else {
            "Your Mule"
        };
        let r = v.title("icon.chest", title, r);
        let y = if self.mule.open {
            self.search_form(v, r)
        } else {
            self.closed(v, Rect::new(r.x, r.y, r.w, 104.0 * k))
        };
        let y = y + 10.0 * k;
        let half = (r.w - 16.0 * k) / 2.0;
        let h = r.bottom() - y;
        self.shown(v, Rect::new(r.x, y, half, h));
        self.guest_list(v, Rect::new(r.right() - half, y, half, h));
        self.ui.lists.end(v, lists);
    }

    fn say_mule(&mut self, v: &mut View<'_, '_, '_>, text: String) {
        self.mule.sent(&text);
        v.say(text);
    }

    /// What the page says in place of the search while the mule is not open; where it ends.
    fn closed(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let st = v.st;
        kit::card(v.p, r);
        let c = inside(r, k);
        v.p.text(&st.text, c.x, c.y, "Your mule isn't open.");
        let text = "Use your My Mule gem to summon your mule, then open it. You can search it here while it is open.";
        v.para(c.x, c.y + 19.0 * k, c.w, text);
        let label = "Get a My Mule Gem";
        let w = kit::button_label_width(v.p, label) + 28.0 * k;
        let b = Rect::new(c.x, c.bottom() - 26.0 * k, w, 26.0 * k);
        if self.ui.button(v, b, label, true) {
            self.say_mule(v, GEM.to_owned());
        }
        r.bottom()
    }

    /// The boxes a search is built from; where they end.
    fn search_form(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let st = v.st;
        let command = self.search.command();
        let (step, field_h) = (STEP * k, FIELD_H * k);
        let mut y = r.y;
        let words = Rect::new(r.x, y, r.w * 0.46, field_h);
        let hint = "Words in the name, spells or set";
        let entered = kit::filter_box(
            v.p,
            v.ctx,
            words,
            &mut self.search.words,
            v.typing,
            FIELD,
            hint,
        );
        let go = Rect::new(words.right() + 8.0 * k, y, 84.0 * k, field_h);
        let clear = Rect::new(go.right() + 6.0 * k, y, 84.0 * k, field_h);
        if self.ui.button(v, go, "Search", command.is_ok()) || (entered && command.is_ok()) {
            if let Ok(text) = &command {
                self.say_mule(v, text.clone());
            }
        }
        if self.ui.button(v, clear, "Clear", true) {
            self.search = Search::blank();
            if self.mule.shown != Shown::Everything {
                self.say_mule(v, CLEAR.to_owned());
            }
        }
        let x = clear.right() + 12.0 * k;
        let says = Rect::new(x, y, r.right() - x, field_h);
        if let Some(why) = &self.mule.refused {
            v.cut(&st.text.colour(RED), says, Align::Left, why);
        } else if let Shown::Search(n) = self.mule.shown {
            let found = format!("{} found", items(n, "item"));
            v.cut(&st.text.colour(GREEN), says, Align::Left, &found);
        }
        y += step + 3.0 * k;
        self.choices(v, r, y);
        y += 2.0 * step + 3.0 * k;
        let half = (r.w - 16.0 * k) / 2.0;
        let spells = self.spell_lines(v, Rect::new(r.x, y, half, 0.0));
        let numbers = self.number_lines(v, Rect::new(r.right() - half, y, half, 0.0));
        y = spells.max(numbers) + 4.0 * k;
        let line = Rect::new(r.x, y, r.w, 18.0 * k);
        let says = match &command {
            Ok(text) => format!("Sends: {text}"),
            Err(why) => (*why).to_owned(),
        };
        v.cut(&st.small, line, Align::Left, &says);
        line.bottom()
    }

    /// The eight filters of one choice or word each, in two rows from `y`.
    fn choices(&mut self, v: &mut View<'_, '_, '_>, r: Rect, y: f32) {
        let k = v.k();
        let st = v.st;
        let (ui, s) = (&mut self.ui, &mut self.search);
        let gap = 14.0 * k;
        let w = (r.w - 3.0 * gap) / 4.0;
        let label_w = 68.0 * k;
        let place = |v: &mut View<'_, '_, '_>, i: u8, label: &str| {
            let at = Rect::new(
                r.x + (w + gap) * f32::from(i % 4),
                y + STEP * k * f32::from(i / 4),
                w,
                FIELD_H * k,
            );
            v.cut(
                &st.dim,
                Rect::new(at.x, at.y, label_w - 4.0 * k, at.h),
                Align::Left,
                label,
            );
            Rect::new(at.x + label_w, at.y, at.w - label_w, at.h)
        };
        for (i, label, table, chosen) in [
            (0, "Type", TYPES.as_slice(), &mut s.kind),
            (1, "Skill", &SKILLS, &mut s.skill),
            (2, "Weapon", &WEAPONS, &mut s.weapon),
            (3, "Slot", &SLOTS, &mut s.slot),
            (4, "Damage", &DAMAGE, &mut s.damage),
            (5, "Imbue", &IMBUES, &mut s.imbue),
        ] {
            let at = place(v, i, label);
            ui.controls.push((label.to_owned(), at));
            choose(v, ui, LIST + u32::from(i), at, table, chosen);
        }
        for (i, label, text) in [(6, "Material", &mut s.material), (7, "Set", &mut s.set)] {
            let at = place(v, i, label);
            let id = FIELD + u32::from(i);
            kit::filter_box(v.p, v.ctx, at, text, v.typing, id, "Any");
        }
    }

    /// The spells an item must have, or must not, from `r`'s top; where they end.
    fn spell_lines(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        v.titled(r.x, r.y, "menu.spellbook", "Spells");
        let mut y = r.y + 23.0 * k;
        let (ui, spells) = (&mut self.ui, &mut self.search.spells);
        for (s, n) in spells.iter_mut().zip(0_u32..) {
            let has = Rect::new(r.x, y, 118.0 * k, FIELD_H * k);
            let names = ["Has", "Doesn't have"];
            let picked = ui
                .lists
                .choice(v, LIST + 16 + n, has, &names, usize::from(s.without));
            if let Some(i) = picked {
                s.without = i == 1;
            }
            let x = has.right() + 6.0 * k;
            let at = Rect::new(x, y, r.right() - x, has.h);
            let id = FIELD + 16 + n;
            let hint = "Part of a spell's name";
            kit::filter_box(v.p, v.ctx, at, &mut s.text, v.typing, id, hint);
            y += STEP * k;
        }
        if spells.len() < LINES {
            let b = Rect::new(r.x, y, 150.0 * k, FIELD_H * k);
            if ui.button(v, b, "Add Another Spell", true) {
                spells.push(Spell::default());
            }
            y += STEP * k;
        }
        y
    }

    /// The numbers to compare from `r`'s top; where they end.
    fn number_lines(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        v.titled(r.x, r.y, "icon.lens", "Numbers");
        let mut y = r.y + 23.0 * k;
        let (ui, numbers) = (&mut self.ui, &mut self.search.numbers);
        for (s, n) in numbers.iter_mut().zip(0_u32..) {
            let of = Rect::new(r.x, y, r.w * 0.48, FIELD_H * k);
            let names = NUMBERS.map(|c| c.0);
            if let Some(i) = ui.lists.choice(v, LIST + 32 + n, of, &names, s.of) {
                s.of = i;
            }
            let how = Rect::new(of.right() + 6.0 * k, y, r.w * 0.28, of.h);
            let names = COMPARISONS.map(|c| c.0);
            if let Some(i) = ui.lists.choice(v, LIST + 48 + n, how, &names, s.compare) {
                s.compare = i;
            }
            let x = how.right() + 6.0 * k;
            let at = Rect::new(x, y, r.right() - x, of.h);
            let id = FIELD + 32 + n;
            kit::text_box_aligned(v.p, v.ctx, at, &mut s.typed, v.typing, id, Align::Right);
            y += STEP * k;
        }
        if numbers.len() < LINES {
            let b = Rect::new(r.x, y, 150.0 * k, FIELD_H * k);
            if ui.button(v, b, "Add Another Number", true) {
                numbers.push(Number::default());
            }
            y += STEP * k;
        }
        y
    }

    /// How full the mule is, the page its window shows, and Spell Components Only.
    fn shown(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "icon.bag", "In the Mule's Window");
        let mut y = r.y + 25.0 * k;
        if let Some((used, all)) = self.mule.storage {
            let says = format!(
                "{} of {} storage slots used",
                commas(used.into()),
                commas(all.into())
            );
            v.cut(
                &st.text,
                Rect::new(r.x, y, r.w, 18.0 * k),
                Align::Left,
                &says,
            );
            #[allow(clippy::cast_precision_loss)] // LINT-OK: thousands of slots.
            let full = (used as f32 / all.max(1) as f32).clamp(0.0, 1.0);
            y += 20.0 * k;
            kit::gauge(v.p, Rect::new(r.x, y, r.w * 0.7, 10.0 * k), full, GOLD);
            y += 18.0 * k;
        }
        if !self.mule.open {
            let text = "JawnTide says how full your mule is each time you open it.";
            v.para(r.x, y, r.w, text);
            return;
        }
        let row = Rect::new(r.x, y, r.w, 22.0 * k);
        let only = matches!(self.mule.shown, Shown::Components(_));
        let label = "Show Only Spell Components";
        self.ui.controls.push((label.to_owned(), row));
        if let Some(on) = kit::check_row(v.p, v.ctx, row, only, &st.text, label) {
            self.say_mule(v, components_command(on).to_owned());
        }
        y = row.bottom() + 6.0 * k;
        let Some(p) = self.mule.page else {
            let says = match self.mule.shown {
                Shown::Everything => "The window shows everything in your mule.".to_owned(),
                Shown::Search(n) => {
                    format!("The window shows only the {} found.", items(n, "item"))
                }
                Shown::Components(n) => format!(
                    "The window shows only spell components: {}.",
                    items(n, "stack")
                ),
            };
            v.para(r.x, y, r.w, &says);
            return;
        };
        let says = format!(
            "Page {} of {}, items {} to {} of {}",
            p.page,
            p.pages,
            commas(p.first.into()),
            commas(p.last.into()),
            commas(p.count.into())
        );
        v.cut(
            &st.text,
            Rect::new(r.x, y, r.w, 18.0 * k),
            Align::Left,
            &says,
        );
        y += 22.0 * k;
        let back = Rect::new(r.x, y, 90.0 * k, FIELD_H * k);
        let on = Rect::new(back.right() + 6.0 * k, y, 90.0 * k, back.h);
        if self.ui.button(v, back, "Previous", p.page > 1) {
            self.say_mule(v, page_command(p.page - 1));
        }
        if self.ui.button(v, on, "Next", p.page < p.pages) {
            self.say_mule(v, page_command(p.page + 1));
        }
    }

    /// Who else may use the mule, and the box that adds someone.
    fn guest_list(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "icon.players", "Who Else Can Use Your Mule");
        if let (Some(g), Some(most)) = (&self.mule.guests, self.mule.most_guests) {
            let line = Rect::new(r.x, r.y, r.w, 18.0 * k);
            let says = format!("{} of {most}", g.len());
            v.p.text_in(&st.small, line, Align::Right, &says);
        }
        let foot = 48.0 * k;
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k - foot);
        let mut said = None;
        match &self.mule.guests {
            None => {
                kit::well(v.p, list);
                v.unread((&GUESTS, 0), list);
            }
            Some(names) if names.is_empty() => {
                empty(v, list, "Nobody else can use your mule.");
            }
            Some(names) => {
                let columns = [("Name", 3.0, Align::Left), ("", 1.0, Align::Right)];
                let rows = (names.len(), BUTTON_ROW * k);
                let mut scroll = self.ui.guests;
                let ui = &mut self.ui;
                table(
                    v,
                    list,
                    &columns,
                    rows,
                    &mut scroll,
                    &mut |v, i, c, whole| {
                        v.cut(&st.text, c[0], Align::Left, &names[i]);
                        let b = Rect::new(c[1].x, c[1].y + 2.0 * k, c[1].w, c[1].h - 4.0 * k);
                        if whole && ui.button(v, b, "Remove", true) {
                            said = guest_command(false, &names[i]);
                        }
                    },
                );
                self.ui.guests = scroll;
            }
        }
        let y = list.bottom() + 6.0 * k;
        let field = Rect::new(r.x, y, r.w - 90.0 * k, FIELD_H * k);
        let hint = "Character name";
        let id = FIELD + 64;
        let entered = kit::filter_box(v.p, v.ctx, field, &mut self.ui.guest, v.typing, id, hint);
        let add = guest_command(true, &self.ui.guest);
        let b = Rect::new(field.right() + 6.0 * k, y, 84.0 * k, field.h);
        if self.ui.button(v, b, "Add", add.is_some()) || entered {
            if add.is_some() {
                self.ui.guest.clear();
            }
            said = said.or(add);
        }
        let line = Rect::new(r.x, field.bottom() + 3.0 * k, r.w, ROW * k - 4.0 * k);
        let text = "They can take anything out while your mule is summoned.";
        v.cut(&st.small, line, Align::Left, text);
        if let Some(text) = said {
            self.say_mule(v, text);
        }
    }
}

/// `n` items, or stacks, in words.
fn items(n: u32, what: &str) -> String {
    let end = if n == 1 { "" } else { "s" };
    format!("{} {what}{end}", commas(n.into()))
}
