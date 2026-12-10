//! The Monsters window's list: the bar over it, the name rules and the table of monsters with the
//! DEFAULT row on top, laid out as RynthAi's Damage panel.

use std::collections::BTreeMap;

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Face;

use super::super::automation::{RuleView, WeaponPick};
use super::pen::{Pen, Who, CELL, CONTROL};
use super::popup::{Field, Pop, Popup};
use super::{model, HealthFrom, EXPRESSION_BOX, NAME_BOX, SEARCH_BOX};
use crate::draw::Rect;
use crate::ui::monsters::plain_name;
use crate::ui::paint::Align;

/// A column that sorts the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Monster,
    Priority,
    Health,
    Weak,
    Weapon,
    Prefer,
    Kills,
    Seconds,
}

/// The table's columns: heading, share of the width, and what pressing the heading sorts by.
const COLUMNS: [(&str, f32, Option<Column>); 13] = [
    ("", 30.0, None),
    ("Monster", 206.0, Some(Column::Monster)),
    ("Priority", 112.0, Some(Column::Priority)),
    ("HP", 60.0, Some(Column::Health)),
    ("Weak to", 84.0, Some(Column::Weak)),
    ("Weapon", 160.0, Some(Column::Weapon)),
    ("Offhand", 110.0, None),
    ("Pet", 76.0, None),
    ("Prefer", 104.0, Some(Column::Prefer)),
    ("Kills", 52.0, Some(Column::Kills)),
    ("Sec/Kill", 72.0, Some(Column::Seconds)),
    ("Debuffs", 84.0, None),
    ("", 30.0, None),
];

/// A row's height, in RynthAi pixels.
const ROW: f32 = 24.0;
/// The most name rules shown before their list scrolls.
const RULES_SHOWN: usize = 5;

/// What the expression boxes say.
pub(super) const EXPRESSION_TIP: [&str; 3] = [
    "VTank's monster expression, as RynthAi reads it: name, species, typeid, maxhp, range, \
     metastate; == != < > && || ! and # for a pattern (name#Olthoi).",
    "A rule with one is used only while it holds, before any name rule; with a name too, the \
     name must also hold.",
    "Type it and press Enter; empty matches by name alone.",
];
const NO_RESET: &str = "This world doesn't let the client keep what you observe.";
const NO_TIER: &str = "Only a RynthCore server plugin tells a monster's difficulty tier; Pyreal's \
                       worlds send none, so there is nothing to choose.";

const NAME_RULE_TIP: &str = "A rule covers every monster whose name contains it. The first match \
                             from the top decides; a monster's own rule wins over all of them.";

/// A monster in the table.
#[derive(Debug, Clone, Default)]
pub(super) struct Row {
    pub name: String,
    pub nearby: bool,
    pub selected: bool,
    pub kills: Option<u32>,
    pub seconds: Option<f64>,
    /// Something was observed of it, to be forgotten.
    pub recorded: bool,
}

impl Pen<'_, '_, '_, '_> {
    /// Every monster the table can list: those named by a rule of their own, those fought, those
    /// in sight and the one selected, by name.
    pub(super) fn rows(&self) -> Vec<Row> {
        let mut by: BTreeMap<String, Row> = BTreeMap::new();
        let mut add = |name: &str| {
            let name = plain_name(name);
            if !name.is_empty() {
                by.entry(name.to_lowercase()).or_insert_with(|| Row {
                    name: name.to_owned(),
                    ..Row::default()
                });
            }
        };
        for r in self
            .rules
            .iter()
            .filter(|r| !model::is_default(r) && !r.part && !r.name.trim().is_empty())
        {
            add(&r.name);
        }
        if let Some(o) = self.data.observed {
            for m in o
                .by_name
                .values()
                .filter(|m| m.kills > 0 || !m.dealt.is_empty() || !m.taken.is_empty())
            {
                add(&m.name);
            }
        }
        for n in &self.data.nearby {
            add(n);
        }
        if let Some((_, n)) = self.data.selected() {
            add(n);
        }
        let selected = self.data.selected().map(|(_, n)| plain_name(n));
        let mut rows: Vec<Row> = by.into_values().collect();
        for row in &mut rows {
            row.nearby = self
                .data
                .nearby
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&row.name));
            row.selected = selected.is_some_and(|n| n.eq_ignore_ascii_case(&row.name));
            if let Some(m) = self.data.record(&row.name) {
                row.recorded = true;
                row.kills = (m.kills > 0).then_some(m.kills);
                row.seconds = m.time_to_kill();
            }
        }
        rows
    }

    fn health(&self, name: &str) -> Option<(u32, HealthFrom)> {
        self.data.fact(name).and_then(|f| f.health)
    }

    /// The first type a monster is weak to and what gets through of it.
    fn weakest(&self, name: &str) -> Option<(String, f32)> {
        let f = self.data.fact(name)?;
        let key = f.weak.first()?;
        let share = f.shares.iter().find(|(k, _)| k == key).map(|(_, s)| *s)?;
        Some((key.clone(), share))
    }

    /// The rows shown: those the search and the weapon filter leave, sorted.
    fn shown(&self, rows: &[Row]) -> Vec<Row> {
        let words = self.s.search.trim().to_lowercase();
        let mut shown: Vec<Row> = rows
            .iter()
            .filter(|r| words.is_empty() || r.name.to_lowercase().contains(&words))
            .filter(|r| {
                self.s
                    .weapon_filter
                    .as_ref()
                    .is_none_or(|w| model::fought(&self.rules, &r.name).weapon == *w)
            })
            .cloned()
            .collect();
        if let Some((column, reverse)) = self.s.sort {
            shown.sort_by(|a, b| {
                let rule = |r: &Row| model::fought(&self.rules, &r.name);
                // Numbers put the biggest first, names go from A.
                let o = match column {
                    Column::Monster => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    Column::Priority => rule(b).priority.cmp(&rule(a).priority),
                    Column::Health => self
                        .health(&b.name)
                        .map(|h| h.0)
                        .cmp(&self.health(&a.name).map(|h| h.0)),
                    Column::Weak => {
                        let key = |r: &Row| self.weakest(&r.name).map_or(0.0, |w| w.1);
                        key(b).total_cmp(&key(a))
                    }
                    Column::Weapon => {
                        let key = |r: &Row| model::weapon_words(&rule(r).weapon, false, None);
                        key(a).cmp(&key(b))
                    }
                    Column::Prefer => rule(a).style.cmp(&rule(b).style),
                    Column::Kills => b.kills.cmp(&a.kills),
                    Column::Seconds => b
                        .seconds
                        .unwrap_or(-1.0)
                        .total_cmp(&a.seconds.unwrap_or(-1.0)),
                };
                if reverse {
                    o.reverse()
                } else {
                    o
                }
            });
        }
        if !self.s.nearby_off {
            shown.sort_by_key(|r| match (r.selected, r.nearby) {
                (true, _) => 0,
                (_, true) => 1,
                _ => 2,
            });
        }
        shown
    }

    pub(super) fn list(&mut self, body: Rect) {
        let rows = self.rows();
        self.s.wanted = rows.iter().map(|r| r.name.clone()).collect();
        let (x, w) = (body.x, body.w);
        let shown = self.shown(&rows);
        let mut y = self.top_bar(x, body.y, w);
        y = self.name_rules(x, y, w, shown.len());
        self.table(Rect::new(x, y, w, body.bottom() - y), &rows, &shown);
    }

    fn top_bar(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let h = self.u(CONTROL);
        let gap = self.u(6.0);
        let at = |from: f32, width: f32, pen: &Self| Rect::new(from, y, pen.u(width), h);
        let weapon = at(x, 170.0, self);
        let search = at(weapon.right() + gap, 200.0, self);
        let nearby = at(search.right() + gap, 110.0, self);
        let prefer = at(nearby.right() + gap, 150.0, self);
        // Adding and the stats keep to the right.
        let tier = Rect::new(x + w - self.u(90.0), y, self.u(90.0), h);
        let reset = Rect::new(tier.x - gap - self.u(100.0), y, self.u(100.0), h);
        let add = Rect::new(reset.x - gap - self.u(196.0), y, self.u(196.0), h);

        let filter = self
            .s
            .weapon_filter
            .as_ref()
            .map_or_else(|| "All".to_owned(), |w| model::weapon_words(w, false, None));
        let label = format!("Weapon: {filter}");
        let set = self.s.weapon_filter.is_some();
        if self.choice("weapon filter", weapon, &label, set) {
            self.open(Popup::new(Pop::WeaponFilter, weapon));
        }
        let mut words = std::mem::take(&mut self.s.search);
        let mut focus = self.s.focus;
        self.entry(
            "search",
            search,
            &mut words,
            &mut focus,
            SEARCH_BOX,
            "Search monster",
        );
        self.s.focus = focus;
        self.s.search = words;
        let look = if self.s.nearby_off {
            Look::Plain
        } else {
            Look::Lit
        };
        if self.key("nearby first", nearby, "Nearby first", look) {
            self.s.nearby_off = !self.s.nearby_off;
        }
        let style = self
            .resolve(&Who::Anything)
            .map_or_else(String::new, |(_, r)| r.style);
        let label = format!("Prefer: {}", model::named(&model::PREFER, &style));
        if self.choice("prefer", prefer, &label, !style.is_empty()) {
            self.open(Popup::new(Pop::Pick(Who::Anything, Field::Prefer), prefer));
        }
        let selected = self.data.selected().map(|(_, n)| plain_name(n).to_owned());
        let look = if selected.is_some() {
            Look::Plain
        } else {
            Look::Off("Select a monster in the world first.")
        };
        if self.key("add selected", add, "Add the selected monster", look) {
            if let Some(name) = selected {
                if model::own(&self.rules, &name).is_none() {
                    let rule = model::copy_for(&self.rules, &name);
                    self.set(None, rule);
                }
                self.show(Who::Monster(name));
            }
        }
        let look = if self.data.observed.is_some() {
            Look::Plain
        } else {
            Look::Off(NO_RESET)
        };
        if self.key("reset stats", reset, "Reset stats", look) {
            self.open(Popup::new(Pop::ResetStats, reset));
        }
        self.key("tier", tier, "Tier: none", Look::Off(NO_TIER));
        y + h + self.u(10.0)
    }

    /// The folded list of name rules and its add line, from `y`; where the table starts.
    fn name_rules(&mut self, x: f32, mut y: f32, w: f32, shown: usize) -> f32 {
        let named: Vec<(usize, RuleView)> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| !model::is_default(r))
            .map(|(i, r)| (i, r.clone()))
            .collect();
        let h = self.u(CELL);
        let head = Rect::new(x, y, self.u(150.0), h);
        let label = format!("Name rules ({})", named.len());
        let look = if self.s.rules_open {
            Look::Lit
        } else {
            Look::Plain
        };
        if self.key("name rules", head, &label, look) {
            self.s.rules_open = !self.s.rules_open;
            self.s.delete_rule = None;
        }
        let t = self.ui.t;
        let hint = Rect::new(head.right() + self.u(10.0), y, self.u(520.0), h);
        self.text(
            hint,
            Face::Narrow10,
            t.dim,
            Align::Left,
            "One rule for many monsters (e.g. Olthoi), or for one you haven't met yet.",
        );
        if self.ui.ctx.over_quiet(&hint) {
            self.tip("Name rules", &[NAME_RULE_TIP]);
        }
        let weapons = self.data.combat.weapons.len();
        let status = format!(
            "{shown} {} \u{b7} {weapons} {}",
            if shown == 1 { "row" } else { "rows" },
            if weapons == 1 { "weapon" } else { "weapons" },
        );
        let sr = Rect::new(x + w - self.u(240.0), y, self.u(240.0), h);
        self.text(sr, Face::Narrow10, t.dim, Align::Right, &status);
        y += h + self.u(6.0);
        if !self.s.rules_open {
            return y + self.u(2.0);
        }
        let row = self.u(ROW);
        if named.is_empty() {
            let r = Rect::new(x + self.u(8.0), y, w, row);
            self.text(
                r,
                Face::Narrow11,
                t.dim,
                Align::Left,
                "No name rules yet. Add one below.",
            );
            y += row;
        } else {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: a count of rules.
            let (count, most) = (named.len() as f32, named.len().min(RULES_SHOWN) as f32);
            let area = Rect::new(x, y, w, row * most);
            let mut offset = self.s.rules_scroll;
            flat::scroll(&mut self.ui, "rules scroll", area, row * count, &mut offset);
            self.s.rules_scroll = offset;
            let first = first_row(offset, row);
            for (n, (at, rule)) in named.iter().skip(first).take(RULES_SHOWN).enumerate() {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: at most five rows.
                let ry = y + row * n as f32;
                let r = Rect::new(x, ry, w - self.u(10.0), row);
                flat::table_row(&mut self.ui, r, first + n, RowMark::default());
                self.name_rule(r, *at, rule);
            }
            y += area.h;
        }
        y = self.add_line(x, y + self.u(4.0));
        y + self.u(10.0)
    }

    fn name_rule(&mut self, r: Rect, at: usize, rule: &RuleView) {
        let who = Who::Rule {
            at,
            name: rule.name.clone(),
        };
        let h = self.u(CELL);
        let y = r.y + (r.h - h) / 2.0;
        let gap = self.u(6.0);
        let name = Rect::new(r.x + self.u(4.0), y, self.u(280.0), h);
        let label = if rule.name.trim().is_empty() {
            "(by expression)".to_owned()
        } else if rule.part {
            rule.name.clone()
        } else {
            format!("{} (this monster)", rule.name)
        };
        let id = if rule.name.trim().is_empty() {
            format!("#{at}")
        } else {
            rule.name.clone()
        };
        let accent = self.ui.t.accent;
        if self.link(&format!("rule {id}"), name, &label, accent) {
            self.show(who.clone());
        }
        let pri = Rect::new(name.right() + gap, y, self.u(104.0), h);
        self.priority(&who, pri, rule.priority, true);
        let expr = Rect::new(pri.right() + gap, y, self.u(240.0), h);
        self.expression_box(&who, rule, expr, &format!("expression {id}"));
        let edit = Rect::new(expr.right() + gap, y, self.u(60.0), h);
        if self.key(&format!("edit rule {id}"), edit, "Edit", Look::Plain) {
            self.show(who);
        }
        let asked = self.s.delete_rule.as_deref() == Some(id.as_str());
        let x = Rect::new(edit.right() + gap, y, self.u(60.0), h);
        let name = format!("delete rule {id}");
        let pressed = if asked {
            self.key(&name, x, "Delete?", Look::Danger)
        } else {
            flat::icon_key(
                &mut self.ui,
                &name,
                x,
                Glyph::X,
                Look::Danger,
                None,
                "Delete rule\nPress again to delete it.",
            )
        };
        if pressed {
            if asked {
                self.s.delete_rule = None;
                self.remove(at);
            } else {
                self.s.delete_rule = Some(id);
            }
        }
    }

    /// The box a rule's match expression is typed into.
    pub(super) fn expression_box(&mut self, who: &Who, rule: &RuleView, r: Rect, name: &str) {
        if self.ui.ctx.over_quiet(&r) {
            self.tip("Match expression", &EXPRESSION_TIP);
        }
        let set = model::by_expression(rule);
        let words = if set {
            rule.expression.as_str()
        } else {
            "by name only"
        };
        if let Some(text) = self.typed(
            name,
            &format!("expression {}", who.key()),
            r,
            words,
            set,
            false,
        ) {
            let text = text.trim();
            let text = if text.eq_ignore_ascii_case("by name only") {
                ""
            } else {
                text
            };
            // A rule with no name needs its expression: emptying it leaves the rule as it was.
            if !text.is_empty() || !rule.name.trim().is_empty() {
                let text = text.to_owned();
                self.edit(who, |r| r.expression = text);
            }
        }
    }

    fn add_line(&mut self, x: f32, y: f32) -> f32 {
        let h = self.u(CELL);
        let gap = self.u(6.0);
        let name = Rect::new(x + self.u(4.0), y, self.u(280.0), h);
        let mut text = std::mem::take(&mut self.s.new_name);
        let mut focus = self.s.focus;
        let mut entered = self.entry(
            "new name part",
            name,
            &mut text,
            &mut focus,
            NAME_BOX,
            "Name part, e.g. Olthoi",
        );
        self.s.new_name = text;
        let expr = Rect::new(name.right() + gap + self.u(110.0), y, self.u(240.0), h);
        if self.ui.ctx.over_quiet(&expr) {
            self.tip("Match expression", &EXPRESSION_TIP);
        }
        let mut text = std::mem::take(&mut self.s.new_expression);
        entered |= self.entry(
            "new expression",
            expr,
            &mut text,
            &mut focus,
            EXPRESSION_BOX,
            "Match expression (optional)",
        );
        self.s.focus = focus;
        self.s.new_expression = text;
        let target = Rect::new(expr.right() + gap, y, self.u(60.0), h);
        let selected = self.data.selected().map(|(_, n)| plain_name(n).to_owned());
        let look = if selected.is_some() {
            Look::Plain
        } else {
            Look::Off("Select a monster in the world first.")
        };
        if self.key("target", target, "Target", look) {
            if let Some(n) = selected {
                self.s.new_name = n;
            }
        }
        let add = Rect::new(target.right() + gap, y, self.u(70.0), h);
        let ready = !self.s.new_name.trim().is_empty() || !self.s.new_expression.trim().is_empty();
        let look = if ready {
            Look::Plain
        } else {
            Look::Off("Type part of a name or an expression first.")
        };
        entered |= self.key("add name rule", add, "Add", look);
        if entered && ready {
            self.add_name_rule();
        }
        y + h
    }

    /// A new name rule, a copy of the DEFAULT row as RynthAi makes one; a name that has a rule
    /// already is only shown.
    fn add_name_rule(&mut self) {
        let name = self.s.new_name.trim().to_owned();
        let expression = self.s.new_expression.trim().to_owned();
        self.s.new_name.clear();
        self.s.new_expression.clear();
        self.s.focus = 0;
        if self.rules.iter().any(|r| {
            r.name.trim().eq_ignore_ascii_case(&name)
                && r.expression.trim().eq_ignore_ascii_case(&expression)
        }) {
            return;
        }
        let mut rule = self
            .resolve(&Who::Anything)
            .map_or_else(RuleView::default, |(_, r)| r);
        rule.name = name;
        rule.expression = expression;
        rule.part = true;
        rule.weapon = WeaponPick::Default;
        rule.off_hand = None;
        rule.off_hand_item = None;
        rule.kite = None;
        rule.pet_damage = None;
        rule.power.clear();
        rule.style.clear();
        self.set(None, rule);
    }

    /// A name that opens its detail: flat, lit under the pointer.
    pub(super) fn link(&mut self, name: &str, r: Rect, label: &str, colour: u32) -> bool {
        let (over, click) = self.hit(name, r);
        if over {
            let key = self.ui.t.key;
            flat::fill(&mut self.ui, r, 3.0, key);
        }
        let inner = Rect::new(r.x + self.u(4.0), r.y, r.w - self.u(8.0), r.h);
        self.text(inner, Face::Narrow11, colour, Align::Left, label);
        click
    }

    /// A priority's minus, typed box and plus.
    pub(super) fn priority(&mut self, who: &Who, r: Rect, value: i32, mine: bool) {
        let title = who.title().to_owned();
        let names = [
            format!("priority down {title}"),
            format!("priority up {title}"),
        ];
        let (field, step) = flat::plus_minus(
            &mut self.ui,
            [names[0].as_str(), names[1].as_str()],
            r,
            [Look::Plain, Look::Plain],
        );
        if step != 0 {
            self.edit(who, |rule| {
                rule.priority = model::priority_step(rule.priority, step > 0);
            });
        }
        // As this frame's presses leave it.
        let now = match who {
            Who::Monster(n) => model::fought(&self.rules, n).priority,
            _ => self.resolve(who).map_or(value, |(_, r)| r.priority),
        };
        if self.ui.ctx.over_quiet(&field) {
            self.tip(
                "Priority",
                &[
                    "Higher is fought first, up to 999. Type a number and press Enter.",
                    "0 = never attacked or tracked, even when it attacks you.",
                ],
            );
        }
        if let Some(text) = self.typed(
            &format!("priority {title}"),
            &format!("priority {}", who.key()),
            field,
            &model::priority_shown(now),
            mine,
            true,
        ) {
            if let Some(p) = model::priority_typed(&text) {
                self.edit(who, |rule| rule.priority = p);
            }
        }
    }

    fn table(&mut self, area: Rect, rows: &[Row], shown: &[Row]) {
        let scroll_room = self.u(10.0);
        let total: f32 = COLUMNS.iter().map(|c| c.1).sum();
        let kx = (area.w - scroll_room) / total;
        let mut x = area.x;
        let cells: Vec<(f32, f32)> = COLUMNS
            .iter()
            .map(|c| {
                let at = (x, c.1 * kx);
                x += c.1 * kx;
                at
            })
            .collect();
        let head_h = self.u(CELL);
        flat::table_head(&mut self.ui, Rect::new(area.x, area.y, area.w, head_h), &[]);
        let t = self.ui.t;
        for ((label, _, sort), (cx, cw)) in COLUMNS.iter().zip(&cells) {
            let r = Rect::new(cx + self.u(4.0), area.y, cw - self.u(6.0), head_h);
            let Some(column) = sort else {
                self.caps(r, label, t.dim, Align::Left);
                continue;
            };
            let (over, click) = self.hit(&format!("sort {label}"), r);
            let sorted = self.s.sort.map(|(c, _)| c) == Some(*column);
            let colour = if sorted {
                t.accent
            } else if over {
                t.text
            } else {
                t.dim
            };
            self.caps(r, label, colour, Align::Left);
            if click {
                // Once sorts, again turns it round, a third time lets it go.
                self.s.sort = match self.s.sort {
                    Some((c, false)) if c == *column => Some((c, true)),
                    Some((c, true)) if c == *column => None,
                    _ => Some((*column, false)),
                };
            }
        }
        let row = self.u(ROW);
        let mut y = area.y + head_h;
        self.default_row(Rect::new(area.x, y, area.w - scroll_room, row), &cells);
        y += row;
        flat::hairline(&mut self.ui, area.x, y, area.w, t.line);
        y += self.u(2.0);
        if shown.is_empty() {
            let why = if rows.is_empty() {
                "No monsters yet. Fight some and they show up here."
            } else {
                "No monsters match the current filter."
            };
            let r = Rect::new(area.x, y + self.u(12.0), area.w, row);
            self.text(r, Face::Narrow11, t.dim, Align::Centre, why);
            return;
        }
        let fit = ((area.bottom() - y) / row).floor().max(1.0);
        let list = Rect::new(area.x, y, area.w, fit * row);
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a count of monsters.
        let content = shown.len() as f32 * row;
        let mut offset = self.s.table_scroll;
        flat::scroll(&mut self.ui, "table scroll", list, content, &mut offset);
        self.s.table_scroll = offset;
        let first = first_row(offset, row);
        let count = usize::try_from(pyreal_primitives::num::to_i32(fit)).unwrap_or(1);
        for (n, m) in shown.iter().skip(first).take(count).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: the rows on screen.
            let ry = y + row * n as f32;
            let r = Rect::new(area.x, ry, area.w - scroll_room, row);
            let mark = RowMark {
                selected: m.selected,
                active: m.nearby && !m.selected,
            };
            flat::table_row(&mut self.ui, r, first + n, mark);
            self.monster_row(r, &cells, m);
        }
    }

    /// Cell `i` of the row `r` with room for its words to start clear of the column's edge.
    fn words(&self, r: Rect, cells: &[(f32, f32)], i: usize) -> Rect {
        let c = self.cell(r, cells, i);
        Rect::new(c.x + self.u(4.0), c.y, c.w - self.u(4.0), c.h)
    }

    /// Cell `i` of the row `r`, a control's height in its middle.
    fn cell(&self, r: Rect, cells: &[(f32, f32)], i: usize) -> Rect {
        let (x, w) = cells[i];
        let h = self.u(CELL);
        Rect::new(x + self.u(2.0), r.y + (r.h - h) / 2.0, w - self.u(4.0), h)
    }

    fn default_row(&mut self, r: Rect, cells: &[(f32, f32)]) {
        let t = self.ui.t;
        let lift = pyreal_rynthai_panel::icons::mix(t.bg, t.accent, 0.08);
        flat::fill(&mut self.ui, r, 0.0, lift);
        let who = Who::Anything;
        let Some((_, rule)) = self.resolve(&who) else {
            return;
        };
        let name = self.cell(r, cells, 1);
        let (over, click) = self.hit("default", name);
        if over {
            flat::fill(&mut self.ui, name, 3.0, t.key);
        }
        let inner = Rect::new(name.x + self.u(4.0), name.y, name.w, name.h);
        self.caps(inner, "DEFAULT", t.accent, Align::Left);
        if click {
            self.show(who.clone());
        }
        if over {
            self.tip(
                "DEFAULT",
                &["The settings every monster without a rule of its own fights by. Press to open them."],
            );
        }
        let pri = self.cell(r, cells, 2);
        self.priority(&who, pri, rule.priority, true);
        let hp = self.cell(r, cells, 3);
        let weak = self.cell(r, cells, 4);
        let label = Rect::new(hp.x, hp.y, weak.right() - hp.x - self.u(6.0), hp.h);
        self.caps(label, "Weapon", t.dim, Align::Right);
        let weapon = self.cell(r, cells, 5);
        let words =
            model::weapon_words(&rule.weapon, true, self.data.facts.fight.weapon.as_deref());
        if self.cell_choice(
            "weapon DEFAULT",
            weapon,
            &words,
            rule.weapon != WeaponPick::Default,
        ) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Weapon), weapon));
        }
        self.off_hand_cell(&who, self.cell(r, cells, 6), &rule, true);
        self.pet_cell(&who, self.cell(r, cells, 7), &rule, true);
        self.prefer_cell(&who, self.cell(r, cells, 8), &rule, true);
        self.debuff_cell(&who, self.cell(r, cells, 11), &rule, true);
    }

    fn off_hand_cell(&mut self, who: &Who, r: Rect, rule: &RuleView, mine: bool) {
        let set = rule.off_hand.is_some() || rule.off_hand_item.is_some();
        let words = model::off_hand_words(rule);
        if self.cell_choice(&format!("off hand {}", who.title()), r, &words, mine && set) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::OffHand), r));
        }
    }

    fn pet_cell(&mut self, who: &Who, r: Rect, rule: &RuleView, mine: bool) {
        let key = rule.pet_damage.as_deref().unwrap_or("");
        let words = model::named(&model::DAMAGE, key).to_owned();
        if self.cell_choice(
            &format!("pet {}", who.title()),
            r,
            &words,
            mine && !key.is_empty(),
        ) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Pet), r));
        }
    }

    fn prefer_cell(&mut self, who: &Who, r: Rect, rule: &RuleView, mine: bool) {
        let words = model::named(&model::PREFER, &rule.style).to_owned();
        if self.cell_choice(
            &format!("prefer {}", who.title()),
            r,
            &words,
            mine && !rule.style.is_empty(),
        ) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Prefer), r));
        }
    }

    fn debuff_cell(&mut self, who: &Who, r: Rect, rule: &RuleView, mine: bool) {
        let letters = model::letters(rule);
        let some = !letters.is_empty();
        let words = if some { letters } else { "none".to_owned() };
        if self.cell_choice(&format!("debuffs {}", who.title()), r, &words, mine && some) {
            self.open(Popup::new(Pop::Debuffs(who.clone()), r));
        }
    }

    /// The D switch: lit while the monster follows the DEFAULT row, N while a name rule.
    fn follows(&mut self, r: Rect, name: &str) {
        let own = model::own(&self.rules, name).is_some();
        let covering = model::deciding(&self.rules, name)
            .filter(|i| !model::is_default(&self.rules[*i]))
            .map(|i| self.rules[i].name.clone());
        let side = r.h.min(r.w);
        let b = Rect::new(r.x + (r.w - side) / 2.0, r.y, side, side);
        let (face, look) = match (&covering, own) {
            (None, _) => ("D", Look::Lit),
            (Some(_), false) => ("N", Look::Lit),
            (Some(_), true) => ("D", Look::Plain),
        };
        let click = self.key(&format!("follow {name}"), b, face, look);
        if self.ui.ctx.over_quiet(&b) {
            let says = match (&covering, own) {
                (None, _) => "Follows DEFAULT. Press to give it its own rule.".to_owned(),
                (Some(n), false) => {
                    format!("Follows the name rule {n}. Press to give it its own rule.")
                }
                (Some(_), true) => "Has its own rule. Press to drop it.".to_owned(),
            };
            self.tip(name, &[&says]);
        }
        if click {
            if own {
                self.back_to_default(name);
            } else {
                let rule = model::copy_for(&self.rules, name);
                self.set(None, rule);
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn monster_row(&mut self, r: Rect, cells: &[(f32, f32)], m: &Row) {
        let name = m.name.clone();
        let t = self.ui.t;
        let who = Who::Monster(name.clone());
        self.follows(self.cell(r, cells, 0), &name);
        let mine = model::own(&self.rules, &name).is_some();
        let rule = model::fought(&self.rules, &name);
        // What the player set on this monster's own rule; the rest comes from other rules.
        let own = model::own(&self.rules, &name).map(|i| self.rules[i].clone());
        let colour = if mine { t.accent } else { t.text };
        let cell = self.cell(r, cells, 1);
        if self.link(&format!("monster {name}"), cell, &name, colour) {
            self.show(who.clone());
        }
        self.priority(&who, self.cell(r, cells, 2), rule.priority, mine);
        let hp = self.words(r, cells, 3);
        match self.health(&name) {
            Some((h, from)) => {
                let colour = if from == HealthFrom::Appraised {
                    t.text
                } else {
                    t.dim
                };
                self.text(hp, Face::Dash10, colour, Align::Left, &h.to_string());
                if self.ui.ctx.over_quiet(&hp) {
                    let says = match from {
                        HealthFrom::Appraised => "As appraised.",
                        HealthFrom::Kills => "Learned from your kills of the name this session.",
                    };
                    self.tip("Health", &[says]);
                }
            }
            None => self.text(hp, Face::Dash10, t.faint, Align::Left, "?"),
        }
        let weak = self.words(r, cells, 4);
        let first = self.weakest(&name);
        let words = first.map_or_else(
            || "?".to_owned(),
            |(k, _)| model::named(&model::DAMAGE, &k).to_owned(),
        );
        self.text(weak, Face::Narrow11, t.text, Align::Left, &words);
        if self.ui.ctx.over_quiet(&weak) {
            self.weakness_tip(&name);
        }
        let weapon = self.cell(r, cells, 5);
        let set = own
            .as_ref()
            .is_some_and(|o| o.weapon != WeaponPick::Default);
        let words = model::weapon_words(&rule.weapon, false, None);
        if self.cell_choice(&format!("weapon {name}"), weapon, &words, set) {
            self.open(Popup::new(Pop::Pick(who.clone(), Field::Weapon), weapon));
        }
        let set = own
            .as_ref()
            .is_some_and(|o| o.off_hand.is_some() || o.off_hand_item.is_some());
        self.off_hand_cell(&who, self.cell(r, cells, 6), &rule, set);
        let set = own.as_ref().is_some_and(|o| o.pet_damage.is_some());
        self.pet_cell(&who, self.cell(r, cells, 7), &rule, set);
        let set = own.as_ref().is_some_and(|o| !o.style.is_empty());
        self.prefer_cell(&who, self.cell(r, cells, 8), &rule, set);
        let kills = m.kills.map_or_else(|| "0".to_owned(), |k| k.to_string());
        self.text(
            self.words(r, cells, 9),
            Face::Dash10,
            t.text,
            Align::Left,
            &kills,
        );
        let seconds = m
            .seconds
            .map_or_else(|| "?".to_owned(), |s| format!("{s:.1}"));
        self.text(
            self.words(r, cells, 10),
            Face::Dash10,
            t.text,
            Align::Left,
            &seconds,
        );
        self.debuff_cell(&who, self.cell(r, cells, 11), &rule, mine);
        if mine || m.recorded {
            let x = self.cell(r, cells, 12);
            let side = x.h.min(x.w);
            let x = Rect::new(x.x + (x.w - side) / 2.0, x.y, side, side);
            if flat::chip(
                &mut self.ui,
                &format!("remove {name}"),
                x,
                Glyph::X,
                "Remove monster\nForget what was observed and your rule for it.",
                false,
            ) {
                self.open(Popup::new(Pop::Forget(name), x));
            }
        }
    }

    /// The weakness row of `name` as a tooltip.
    pub(super) fn weakness_tip(&mut self, name: &str) {
        let Some(f) = self.data.fact(name).filter(|f| !f.shares.is_empty()) else {
            self.tip("Weak to", &["No weakness table knows it yet."]);
            return;
        };
        let mut lines = vec!["Damage taken: 1.0 = full, 0.5 = half.".to_owned()];
        lines.extend(
            f.shares
                .iter()
                .map(|(k, s)| format!("{}: {s:.2}", model::named(&model::DAMAGE, k))),
        );
        lines.push(f.says.clone());
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        self.tip(name, &lines);
    }
}

/// The first row shown at `offset` pixels of rows `row` high.
fn first_row(offset: f32, row: f32) -> usize {
    usize::try_from(pyreal_primitives::num::to_i32((offset / row).round())).unwrap_or(0)
}
