//! The Meta panel's rule list, RynthCore's MetaFace.List:
//!
//! ```text
//!   [file v][refresh][reload][Save As]                          Saved
//!   [Visual][Source][Schedule] | [x Meta][x Debug]
//!   [Filter rules...                   ][Collapse rules][states]
//!        Condition                     | Action
//!   v Hunting  7 rules                                        current
//!     [x] 1  Always                     | None
//!   State: [Hunting                    v][target][+ New Rule]
//! ```
//!
//! A rule shows all of itself, every condition of an All or Any and every action of a Do All on a
//! line of its own, or folds to one line. Move up and down, duplicate and delete show on the row
//! under the pointer and in its right-click menu. A click edits the rule and a drag moves it in its
//! state. Only the rows in sight are drawn.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::draw::Argb;
use pyreal_ui_kit::input::vk;

use super::model::clock::MetaStateClock;
use super::model::editing::MetaRuleEdit;
use super::model::row_text::{MetaLine, MetaRowText, MetaSeg, MetaTone};
use super::model::vocab::MetaVocabulary;
use super::{box_id, faded, fit, off_unless, same, tip_on, BoxLook, MetaFace, Pal, Popup};
use crate::draw::Rect;
use crate::ui::panels::automation::{MetaCmd, MetaRuleDto};

/// Space above and below a rule's lines.
const ROW_PAD: f32 = 3.0;

/// A rule being dragged within its state: the rule, its state, its place when picked up and the
/// gap it would land in.
#[derive(Debug, Clone)]
pub(super) struct Drag {
    index: usize,
    state: String,
    from_gi: usize,
    gap: usize,
    /// The frame's first: its state's rows are known from the next.
    fresh: bool,
}

/// A line of the list, laid out.
#[derive(Debug, Clone, Copy)]
enum Item {
    Header {
        g: usize,
        count: usize,
        hits: usize,
        collapsed: bool,
    },
    Rule {
        index: usize,
        gi: usize,
        count: usize,
        odd: bool,
    },
}

impl MetaFace {
    pub(super) fn tone_colour(&self, pal: &Pal, tone: MetaTone) -> Argb {
        match tone {
            MetaTone::Label => pal.mute,
            MetaTone::State => pal.amber,
            MetaTone::Code => pal.teal,
            MetaTone::Join => pal.faint,
            MetaTone::Dim => pal.faint,
            MetaTone::Warn => pal.danger,
            MetaTone::Value => pal.text_dim,
        }
    }

    pub(super) fn refilter_rules(&mut self) {
        let n = self.data.rules.len();
        self.filter_hit = (0..n)
            .map(|i| {
                self.filter.is_empty()
                    || self
                        .search_text
                        .get(i)
                        .is_some_and(|s| s.contains(&self.filter))
                    || self.data.rules[i]
                        .state
                        .to_lowercase()
                        .contains(&self.filter)
            })
            .collect();
    }

    fn is_current(&self, state: &str) -> bool {
        same(state, &self.data.current_state)
    }

    fn folds(&self, i: usize) -> bool {
        self.full_lines.get(i).is_some_and(|&n| n > 1)
    }

    fn is_folded(&self, i: usize) -> bool {
        self.folds(i) && (self.compact ^ self.rule_flip.contains(&self.rule_key[i]))
    }

    fn set_folded(&mut self, i: usize, folded: bool) {
        if !self.folds(i) {
            return;
        }
        let key = self.rule_key[i].clone();
        if folded == self.compact {
            self.rule_flip.remove(&key);
        } else {
            self.rule_flip.insert(key);
        }
    }

    fn set_all_folded(&mut self, folded: bool) {
        self.compact = folded;
        self.rule_flip.clear();
    }

    fn any_rule_open(&self) -> bool {
        (0..self.full_lines.len()).any(|i| self.folds(i) && !self.is_folded(i))
    }

    fn set_state_folded(&mut self, state: &str, folded: bool) {
        let members: Vec<usize> = self
            .groups
            .iter()
            .filter(|(s, _)| s == state)
            .flat_map(|(_, m)| m.clone())
            .collect();
        for i in members {
            self.set_folded(i, folded);
        }
    }

    fn has_rules_in(&self, state: &str) -> bool {
        self.groups.iter().any(|(s, _)| same(s, state))
    }

    fn set_filter(&mut self, text: &str) {
        self.filter = text.trim().to_lowercase();
        self.refilter_rules();
    }

    // =====================================================================
    //  List view
    // =====================================================================

    pub(super) fn list_view(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let pal = Pal::of(&ui.t);
        let w = area.w;
        let x = area.x;
        let mut y = area.y;
        self.load_save_bar(ui, x, y, w);
        y += ui.px(22.0) + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        self.mode_row(ui, x, y, w);
        y += ui.px(22.0) + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        y = self.filter_row(ui, x, y, w);

        // The note: a change not saved first, in red, then the editor closing under a meta switch,
        // then a current state with no rules.
        let problem = self.save_problem();
        let (note, colour) = if !problem.is_empty() {
            (problem, pal.danger)
        } else if !self.list_note.is_empty() && self.now - self.list_note_at < 8.0 {
            (self.list_note.clone(), pal.amber)
        } else if !self.data.rules.is_empty() && !self.has_rules_in(&self.data.current_state) {
            (
                format!(
                    "The current state, {}, has no rules, so the meta does nothing until something changes the state.",
                    self.data.current_state
                ),
                pal.amber,
            )
        } else {
            (String::new(), 0)
        };
        if !note.is_empty() {
            let style = ui.style(Face::Narrow9, colour, 0.0);
            let lh = ui.p.line_height(&style);
            for line in ui.p.wrap(&style, &note, w) {
                ui.text(style, x, y, lh, &line);
                y += lh;
            }
            y += ui.px(4.0);
        }

        // The Condition | Action head stays over the scrolling list.
        let (line_h, slot_w, num_w, gutter_w) = self.layout_rows(ui);
        if !self.groups.is_empty() {
            let inner_w = if self.list_inner_w > 0.0 {
                self.list_inner_w
            } else {
                w
            };
            y = self.column_header(ui, x, y, w, text_width(ui, inner_w, gutter_w), gutter_w);
            y += ui.px(4.0);
        }
        let bottom_h = ui.px(24.0);
        let list_h = (area.bottom() - y - bottom_h - ui.px(9.0)).max(ui.px(40.0));
        let list = Rect::new(x, y, w, list_h);
        self.rule_list(ui, list, (line_h, slot_w, num_w, gutter_w));
        y += list_h + ui.px(4.0);
        y = Self::separator(ui, x, y, w) + ui.px(4.0);
        self.bottom_bar(ui, x, y, w);
    }

    /// The row layout: the line height, the and / or slot, the number's room and the gutter.
    fn layout_rows(&self, ui: &Ui<'_, '_, '_>) -> (f32, f32, f32, f32) {
        let style = ui.style(Face::Narrow10, ui.t.text, 0.0);
        let line_h = ui.p.line_height(&style).round() + ui.px(2.0);
        let slot_w = ui.measure(&style, "and ") + ui.px(2.0);
        let most = self.groups.iter().map(|(_, m)| m.len()).max().unwrap_or(1);
        let num_w = ui.measure(
            &style,
            if most >= 100 {
                "999"
            } else if most >= 10 {
                "99"
            } else {
                "9"
            },
        );
        let gutter_w = ui.px(36.0) + num_w + ui.px(6.0);
        (line_h, slot_w, num_w, gutter_w)
    }

    /// [Filter rules...  x][Collapse rules][collapse states]. The y under it.
    fn filter_row(&mut self, ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32) -> f32 {
        let pal = Pal::of(&ui.t);
        let h = ui.px(22.0);
        let any_rule_open = self.any_rule_open();
        let style = ui.style(Face::Narrow10, ui.t.text, 0.0);
        let compact_w = ui
            .measure(&style, "Collapse rules")
            .max(ui.measure(&style, "Expand rules"))
            + ui.px(16.0);
        let icon_w = ui.px(26.0);
        let box_w = (w - compact_w - icon_w - ui.px(8.0)).max(ui.px(60.0));
        // Escape in the box clears it.
        let id = box_id("filter");
        if self.focus == id && ui.ctx.input.keys.contains(&vk::ESCAPE) {
            self.filter_text.clear();
            self.set_filter("");
        }
        let mut text = std::mem::take(&mut self.filter_text);
        let box_r = Rect::new(x, y, box_w, h);
        let b = self.text_box(
            ui,
            "filter",
            box_r,
            &mut text,
            BoxLook {
                hint: "Filter rules...",
                glyph: Some(Glyph::Magnifier),
                ..BoxLook::default()
            },
        );
        if b.edited {
            self.set_filter(&text);
        }
        self.filter_text = text;
        if !self.filter.is_empty() {
            let xr = Rect::new(
                box_r.right() - ui.px(20.0),
                y + ui.px(2.0),
                ui.px(18.0),
                ui.px(18.0),
            );
            if Self::glyph_button(ui, "filter clear", xr, Glyph::X, pal.mute, pal.text_dim) {
                self.filter_text.clear();
                self.set_filter("");
            }
            tip_on(ui, xr, "Clear the filter. Esc in the box clears it too.");
        }
        let mut bx = x + box_w + ui.px(4.0);
        let toggle_x = bx;
        let label = if any_rule_open {
            "Collapse rules"
        } else {
            "Expand rules"
        };
        let tr = Rect::new(bx, y, compact_w, h);
        let look = if any_rule_open {
            Look::Plain
        } else {
            Look::Lit
        };
        if self.button(ui, "compact", tr, None, label, look) {
            self.set_all_folded(any_rule_open);
        }
        tip_on(
            ui,
            tr,
            if any_rule_open {
                "Fold every rule to one line. Hover one to see all of it, and its caret opens it again."
            } else {
                "Show every rule in full, with each condition and action on its own line."
            },
        );
        bx = toggle_x + compact_w + ui.px(4.0);
        let any_open = self.groups.iter().any(|(s, _)| !self.collapsed.contains(s));
        let ir = Rect::new(bx, y, icon_w, h);
        if self.icon_button(
            ui,
            "collapse all",
            ir,
            if any_open {
                Glyph::ArrowsIn
            } else {
                Glyph::ArrowsOut
            },
            13.0,
            Look::Plain,
        ) {
            if any_open {
                let all: Vec<String> = self.groups.iter().map(|(s, _)| s.clone()).collect();
                self.collapsed.extend(all);
            } else {
                self.collapsed.clear();
            }
        }
        tip_on(
            ui,
            ir,
            if any_open {
                "Collapse every state"
            } else {
                "Expand every state"
            },
        );
        y + h + ui.px(4.0) + ui.px(4.0)
    }

    /// Condition | Action over the text columns, the line between them dragged. The y under it.
    fn column_header(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        x: f32,
        y: f32,
        w: f32,
        text_w: f32,
        gutter_w: f32,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let hh = ui.px(18.0);
        let tx = x + gutter_w;
        let split = text_w * self.cond_frac;
        let bold = ui.style(Face::NarrowBold11, pal.mute, 0.0);
        ui.text(bold, tx + ui.px(4.0), y, hh, "Condition");
        ui.text(bold, tx + split + ui.px(6.0), y, hh, "Action");
        // The divider: dragged, it moves the split.
        let grip = Rect::new(tx + split - ui.px(3.0), y, ui.px(6.0), hh);
        let h = ui.hit("column split", grip, true);
        if h.click {
            self.split_held = true;
        }
        if self.split_held {
            if ui.ctx.input.down[0] {
                let s = ui.ctx.input.mouse.0 - tx;
                self.cond_frac = (s / text_w).clamp(0.15, 0.85);
            } else {
                self.split_held = false;
            }
        }
        if h.over || self.split_held {
            ui.fill(
                Rect::new(tx + split - 1.0, y + ui.px(2.0), 2.0, hh - ui.px(4.0)),
                pal.teal,
            );
        }
        flat::hairline(ui, x, y + hh - 1.0, w, pal.btn_bord);
        y + hh
    }

    // =====================================================================
    //  Rules
    // =====================================================================

    /// The lines of the list, laid out: each one's top and height from the list's top.
    fn layout_items(&self, line_h: f32, ui: &Ui<'_, '_, '_>) -> (Vec<(f32, f32, Item)>, f32) {
        let filtering = !self.filter.is_empty();
        let bold = ui.style(Face::NarrowBold11, ui.t.text, 0.0);
        let hh = ui.p.line_height(&bold).round() + ui.px(9.0);
        let mut items = Vec::new();
        let mut y = 0.0;
        let mut first = true;
        for (g, (state, members)) in self.groups.iter().enumerate() {
            let hits = if filtering {
                members
                    .iter()
                    .filter(|&&i| self.filter_hit.get(i).copied().unwrap_or(false))
                    .count()
            } else {
                members.len()
            };
            if hits == 0 {
                continue;
            }
            let collapsed = !filtering
                && self.collapsed.contains(state)
                && !self
                    .scroll_to_state
                    .as_ref()
                    .is_some_and(|s| same(s, state));
            if !first {
                y += ui.px(6.0);
            }
            first = false;
            items.push((
                y,
                hh,
                Item::Header {
                    g,
                    count: members.len(),
                    hits,
                    collapsed,
                },
            ));
            y += hh;
            if collapsed {
                continue;
            }
            let mut stripe = 0;
            for (gi, &index) in members.iter().enumerate() {
                if filtering && !self.filter_hit.get(index).copied().unwrap_or(false) {
                    continue;
                }
                let lines = if self.is_folded(index) {
                    1
                } else {
                    self.full_lines.get(index).copied().unwrap_or(1)
                };
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a rule's lines.
                let h = ui.px(ROW_PAD) * 2.0 + lines as f32 * line_h;
                items.push((
                    y,
                    h,
                    Item::Rule {
                        index,
                        gi,
                        count: members.len(),
                        odd: stripe % 2 == 1,
                    },
                ));
                stripe += 1;
                y += h;
            }
        }
        (items, y + ui.px(6.0))
    }

    #[allow(clippy::too_many_lines)]
    fn rule_list(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        list: Rect,
        (line_h, slot_w, num_w, gutter_w): (f32, f32, f32, f32),
    ) {
        let pal = Pal::of(&ui.t);
        if self.groups.is_empty() {
            let style = ui.style(Face::Narrow10, pal.mute, 0.0);
            ui.text(
                style,
                list.x,
                list.y + ui.px(4.0),
                ui.px(16.0),
                "  No rules. Click New Rule to add one.",
            );
            return;
        }
        let filtering = !self.filter.is_empty();
        let (items, content) = self.layout_items(line_h, ui);
        if let Some(s) = self.scroll_to_state.take() {
            if let Some((y, _, _)) = items.iter().find(
                |(_, _, it)| matches!(it, Item::Header { g, .. } if same(&self.groups[*g].0, &s)),
            ) {
                self.collapsed.remove(&s);
                self.list_scroll = *y;
            }
        }
        // Near the list's top or bottom a dragged rule scrolls it, faster nearer the edge.
        if self.drag.is_some() {
            let my = ui.ctx.input.mouse.1;
            let edge = ui.px(28.0);
            if my < list.y + edge {
                self.list_scroll = (self.list_scroll - (list.y + edge - my) * 0.4).max(0.0);
            } else if my > list.bottom() - edge {
                self.list_scroll += (my - (list.bottom() - edge)) * 0.4;
            }
        }
        let bar = flat::scroll(ui, "rules scroll", list, content, &mut self.list_scroll);
        let w = list.w - if bar > 0.0 { bar + ui.px(2.0) } else { 0.0 };
        self.list_inner_w = w;
        let text_w = text_width(ui, w, gutter_w);
        let top = list.y - self.list_scroll;
        let list_hot = self.drag.is_none() && ui.ctx.input.hover(&list);
        // The rows of the dragged rule's state, on screen or not: the drop gap needs them all.
        let slots: Vec<(usize, f32, f32)> = match &self.drag {
            Some(d) => items
                .iter()
                .filter_map(|(y, h, it)| match it {
                    Item::Rule { index, gi, .. }
                        if self
                            .data
                            .rules
                            .get(*index)
                            .is_some_and(|r| r.state == d.state) =>
                    {
                        Some((*gi, top + y, top + y + h))
                    }
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        };
        ui.flush_text();
        ui.p.list.push_clip(list);
        let mut changed = false;
        for (y, h, item) in &items {
            let r = Rect::new(list.x, top + y, w, *h);
            let arming = matches!(item, Item::Rule { index, .. } if self.arming(*index));
            if !arming && (r.bottom() < list.y || r.y > list.bottom()) {
                continue;
            }
            match *item {
                Item::Header {
                    g,
                    count,
                    hits,
                    collapsed,
                } => self.state_header(ui, r, g, count, hits, collapsed, list_hot),
                Item::Rule {
                    index,
                    gi,
                    count,
                    odd,
                } => {
                    if self.rule_row(
                        ui,
                        r,
                        index,
                        gi,
                        count,
                        odd,
                        (line_h, slot_w, num_w, gutter_w, text_w),
                        list_hot,
                    ) {
                        changed = true;
                        break;
                    }
                }
            }
        }
        if changed {
            self.rebuild_caches();
        }
        self.drag_update(ui, list, &slots);
        ui.flush_text();
        ui.p.list.pop_clip();
        if filtering && items.is_empty() {
            let style = ui.style(Face::Narrow10, pal.mute, 0.0);
            ui.text(
                style,
                list.x,
                list.y + ui.px(4.0),
                ui.px(16.0),
                &format!(
                    "  No rule or state matches \"{}\".",
                    self.filter_text.trim()
                ),
            );
        }
    }

    fn arming(&self, index: usize) -> bool {
        self.confirm_delete
            .as_ref()
            .is_some_and(|(rule, i, until)| {
                *i == index
                    && self.now < *until
                    && self
                        .data
                        .rules
                        .get(index)
                        .is_some_and(|r| MetaRuleEdit::same_content(rule, r))
            })
    }

    /// A state's header band: caret, name, rule count, "current" on the meta's state, red while one
    /// of its rules fires. A click folds it, a right-click opens its menu and + adds a rule.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn state_header(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: Rect,
        g: usize,
        count: usize,
        hits: usize,
        collapsed: bool,
        list_hot: bool,
    ) {
        let pal = Pal::of(&ui.t);
        let state = self.groups[g].0.clone();
        let filtering = !self.filter.is_empty();
        let current = self.is_current(&state);
        let firing = self.group_firing.get(g).copied().unwrap_or(false);
        let hot = list_hot && ui.ctx.input.hover(&r);
        let bg = if current { pal.current } else { pal.head };
        flat::fill(
            ui,
            r,
            3.0,
            if hot { mix(bg, pal.text_dim, 0.07) } else { bg },
        );
        if current {
            flat::fill(ui, Rect::new(r.x, r.y, ui.px(3.0), r.h), 1.0, pal.teal);
        }
        let name_colour = if firing { pal.danger } else { pal.amber };
        flat::icon(
            ui,
            if collapsed {
                Glyph::CaretRight
            } else {
                Glyph::CaretDown
            },
            Rect::new(r.x + ui.px(5.0), r.y, ui.px(12.0), r.h),
            10.0,
            faded(name_colour),
        );
        let bold = ui.style(Face::NarrowBold11, name_colour, 0.0);
        let mut nx = r.x + ui.px(22.0);
        nx += ui.text(bold, nx, r.y, r.h, &state) + ui.px(8.0);
        let mut count_text = if filtering {
            format!("{hits} of {count}")
        } else if count == 1 {
            "1 rule".to_owned()
        } else {
            format!("{count} rules")
        };
        if firing {
            count_text += "  • firing";
        }
        let cs = ui.style(
            Face::Narrow10,
            if firing { pal.danger } else { pal.faint },
            0.0,
        );
        let count_w = ui.text(cs, nx, r.y, r.h, &count_text);

        // At the right: [watchdog] [current · 42 s] [+]
        let mut rx = r.right() - ui.px(4.0);
        let mut add = false;
        if hot {
            let pw = ui.px(20.0);
            rx -= pw;
            let ar = Rect::new(rx, r.y + (r.h - ui.px(18.0)) / 2.0, pw, ui.px(18.0));
            add = Self::glyph_button(
                ui,
                &format!("new rule in {state}"),
                ar,
                Glyph::Plus,
                pal.ok,
                pal.text_dim,
            );
            tip_on(ui, ar, &format!("New rule in {state}"));
            rx -= ui.px(4.0);
        }
        if current {
            let small = ui.style(Face::Narrow9, pal.teal, 0.0);
            let tag = if self.clock.known() {
                format!(
                    "current  ·  {}",
                    MetaStateClock::format(self.clock.seconds_in_state(self.now))
                )
            } else {
                "current".to_owned()
            };
            let tw = ui.measure(&small, &tag);
            let th = ui.p.line_height(&small);
            let a = Rect::new(
                rx - tw - ui.px(10.0),
                r.y + (r.h - th - ui.px(4.0)) / 2.0,
                tw + ui.px(10.0),
                th + ui.px(4.0),
            );
            flat::fill(ui, a, 8.0, pal.on);
            flat::edge(ui, a, 8.0, pal.teal);
            ui.text(small, a.x + ui.px(5.0), a.y, a.h, &tag);
            if self.clock.known() {
                tip_on(
                    ui,
                    a,
                    "The meta's current state, and how long it has been in it. \"In state >= N s\" rules count that time.",
                );
            }
            rx = a.x - ui.px(6.0);
            let (left, wd_state) = self.clock.watchdog_left(self.now);
            if left >= 0.0 {
                let wtag = format!(
                    "{}{}",
                    MetaStateClock::format(left),
                    if wd_state.is_empty() {
                        String::new()
                    } else {
                        format!("  → {wd_state}")
                    }
                );
                let ws = ui.style(Face::Narrow9, pal.amber, 0.0);
                let ww = ui.measure(&ws, &wtag) + ui.px(14.0);
                let wa = Rect::new(rx - ww - ui.px(10.0), a.y, ww + ui.px(10.0), a.h);
                if wa.x > nx + count_w + ui.px(8.0) {
                    flat::fill(ui, wa, 8.0, mix(pal.panel_bg, pal.amber, 0.16));
                    flat::edge(ui, wa, 8.0, pal.amber);
                    flat::icon(
                        ui,
                        Glyph::Hourglass,
                        Rect::new(wa.x + ui.px(4.0), wa.y, ui.px(10.0), wa.h),
                        9.0,
                        pal.amber,
                    );
                    ui.text(ws, wa.x + ui.px(17.0), wa.y, wa.h, &wtag);
                    tip_on(
                        ui,
                        wa,
                        &format!(
                            "The watchdog. Unless you move far enough, the meta goes to {} when this runs out.",
                            if wd_state.is_empty() {
                                "its state"
                            } else {
                                wd_state.as_str()
                            }
                        ),
                    );
                }
            }
        }
        let h = ui.hit(&format!("state {state}"), r, true);
        if add {
            let rule = MetaRuleDto {
                state: state.clone(),
                action: 1,
                ..MetaRuleDto::default()
            };
            self.open_editor(None, rule);
            return;
        }
        if h.click && !filtering {
            if collapsed {
                self.collapsed.remove(&state);
            } else {
                self.collapsed.insert(state.clone());
            }
        }
        if h.right {
            self.popup = Some(Popup::StateMenu {
                state,
                at: ui.ctx.input.mouse,
            });
        }
    }

    /// One rule. True when a click changed the list.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn rule_row(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: Rect,
        index: usize,
        gi: usize,
        group_count: usize,
        odd: bool,
        (line_h, slot_w, num_w, gutter_w, text_w): (f32, f32, f32, f32, f32),
        list_hot: bool,
    ) -> bool {
        let pal = Pal::of(&ui.t);
        let Some(rule) = self.data.rules.get(index).cloned() else {
            return false;
        };
        let filtering = !self.filter.is_empty();
        let named = !rule.name.is_empty();
        let folded = self.is_folded(index);
        let dragged = self.drag.as_ref().is_some_and(|d| d.index == index);
        let arming = self.arming(index);
        let firing = rule.last_fired_ms < 1500;
        let hot = list_hot && ui.ctx.input.hover(&r);
        // A table's row as Pyreal's RynthSuite windows draw one: striped, lifted under the
        // pointer, and a rule that fired just now marked as the row that matched.
        flat::table_row(
            ui,
            r,
            usize::from(odd),
            RowMark {
                selected: false,
                active: firing,
            },
        );
        let bg = if firing { pal.fired } else { pal.ground };
        let mut changed = false;

        // The gutter: the fold caret, the enable box, the rule's place in its state.
        let first_y = r.y + ui.px(ROW_PAD);
        let mut caret_hot = false;
        if self.folds(index) {
            let cr = Rect::new(
                r.x + ui.px(2.0),
                first_y + (line_h - ui.px(16.0)) / 2.0,
                ui.px(14.0),
                ui.px(16.0),
            );
            if Self::glyph_button(
                ui,
                &format!("fold {index}"),
                cr,
                if folded {
                    Glyph::CaretRight
                } else {
                    Glyph::CaretDown
                },
                faded(pal.text_dim),
                pal.teal,
            ) {
                self.set_folded(index, !folded);
            }
            caret_hot = ui.ctx.input.hover(&cr);
            tip_on(
                ui,
                cr,
                if folded {
                    "Show all of this rule"
                } else {
                    "Fold this rule to one line"
                },
            );
        }
        let er = Rect::new(
            r.x + ui.px(16.0),
            first_y + (line_h - ui.px(16.0)) / 2.0,
            ui.px(16.0),
            ui.px(16.0),
        );
        if Self::glyph_button(
            ui,
            &format!("enable {index}"),
            er,
            if rule.enabled {
                Glyph::CheckSquare
            } else {
                Glyph::Square
            },
            if rule.enabled { pal.ok } else { pal.mute },
            pal.text_dim,
        ) {
            let on = !rule.enabled;
            self.data.rules[index].enabled = on;
            self.send_edit(MetaCmd::SetRuleEnabled(index, on));
        }
        tip_on(
            ui,
            er,
            if rule.enabled {
                "Enabled. Click to disable."
            } else {
                "Disabled. Click to enable."
            },
        );
        if (hot && !filtering) || dragged {
            // Under the pointer the number becomes a grip: the row drags.
            flat::icon(
                ui,
                Glyph::DotsSixVertical,
                Rect::new(r.x + ui.px(34.0), first_y, num_w + ui.px(4.0), line_h),
                10.0,
                if dragged { pal.teal } else { pal.mute },
            );
        } else {
            let num = (gi + 1).to_string();
            let style = ui.style(Face::Narrow10, pal.faint, 0.0);
            let nw = ui.measure(&style, &num);
            ui.text(style, r.x + ui.px(36.0) + num_w - nw, first_y, line_h, &num);
        }

        // The name on its own line, the condition | action text and the line between them.
        let tx = r.x + gutter_w;
        let split = tx + text_w * self.cond_frac;
        let fade = !rule.enabled || dragged;
        let mut cut = false;
        let cond_x = tx + ui.px(4.0);
        let cond_max = split - ui.px(6.0);
        let act_x = split + ui.px(6.0);
        let act_max = r.right() - ui.px(6.0);
        let mut body_y = first_y;
        if named && !folded {
            cut |= self.draw_name(ui, cond_x, first_y, line_h, act_max, &rule.name, fade);
            body_y += line_h;
        }
        let line_top = if named && !folded {
            first_y + line_h
        } else {
            r.y
        };
        ui.fill(
            Rect::new(split, line_top, 1.0, r.bottom() - line_top),
            mix(pal.btn_bord, pal.ground, 0.4),
        );
        if folded {
            if named {
                cut |= self.draw_name(ui, cond_x, first_y, line_h, cond_max, &rule.name, fade);
            } else if let Some(segs) = self.cond_compact.get(index).cloned() {
                cut |= self.draw_segs(ui, cond_x, first_y, line_h, cond_max, &segs, fade);
            }
            if let Some(segs) = self.act_compact.get(index).cloned() {
                cut |= self.draw_segs(ui, act_x, first_y, line_h, act_max, &segs, fade);
            }
        } else {
            for (col_x, max, lines) in [
                (cond_x, cond_max, self.cond_lines.get(index).cloned()),
                (act_x, act_max, self.act_lines.get(index).cloned()),
            ] {
                for (i, l) in lines.unwrap_or_default().iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)] // LINT-OK: a rule's lines.
                    let ly = body_y + i as f32 * line_h;
                    cut |= self.draw_line(ui, col_x, ly, line_h, max, slot_w, l, fade);
                }
            }
        }

        // The row's tools under the pointer, and while delete waits for its second click.
        let mut tool_hot = false;
        if hot || arming {
            let bs = ui.px(18.0);
            let gap = ui.px(2.0);
            let del_w = if arming {
                self.btn_w(ui, None, "Delete?", 50.0)
            } else {
                bs
            };
            let tools_w = bs * 3.0 + gap * 3.0 + del_w;
            let mut bx = r.right() - ui.px(4.0) - tools_w;
            let by = r.y + ui.px(1.0).max(ui.px(ROW_PAD) + (line_h - bs) / 2.0);
            flat::fill(
                ui,
                Rect::new(
                    bx - ui.px(4.0),
                    by - 1.0,
                    r.right() - 1.0 - (bx - ui.px(4.0)),
                    bs + 2.0,
                ),
                3.0,
                bg,
            );
            let can_move = !filtering;
            let look = Look::Plain;
            let move_tip = |dir: &str| {
                if can_move {
                    dir.to_owned()
                } else {
                    "Clear the filter to move rules".to_owned()
                }
            };
            let ur = Rect::new(bx, by, bs, bs);
            if self.icon_button(
                ui,
                &format!("up {index}"),
                ur,
                Glyph::ArrowUp,
                10.0,
                off_unless(look, can_move && gi > 0),
            ) {
                changed |= self.move_rule(index, -1);
            }
            tool_hot |= ui.ctx.input.hover(&ur);
            tip_on(ui, ur, &move_tip("Move up"));
            bx += bs + gap;
            let dr = Rect::new(bx, by, bs, bs);
            if self.icon_button(
                ui,
                &format!("down {index}"),
                dr,
                Glyph::ArrowDown,
                10.0,
                off_unless(look, can_move && gi + 1 < group_count),
            ) {
                changed |= self.move_rule(index, 1);
            }
            tool_hot |= ui.ctx.input.hover(&dr);
            tip_on(ui, dr, &move_tip("Move down"));
            bx += bs + gap;
            let cr = Rect::new(bx, by, bs, bs);
            if self.icon_button(
                ui,
                &format!("duplicate {index}"),
                cr,
                Glyph::Copy,
                10.0,
                look,
            ) {
                changed |= self.duplicate(index);
            }
            tool_hot |= ui.ctx.input.hover(&cr);
            tip_on(ui, cr, "Duplicate rule");
            bx += bs + gap;
            let xr = Rect::new(bx, by, del_w, bs);
            let del = if arming {
                self.button(
                    ui,
                    &format!("delete {index}"),
                    xr,
                    None,
                    "Delete?",
                    Look::Danger,
                )
            } else {
                self.icon_button(
                    ui,
                    &format!("delete {index}"),
                    xr,
                    Glyph::Trash,
                    10.0,
                    Look::Danger,
                )
            };
            if del {
                // A rule with anything in it takes a second click within 3 s. An empty one goes at once.
                if arming || MetaRuleEdit::is_placeholder(&rule) {
                    changed |= self.delete(index);
                } else {
                    self.confirm_delete = Some((rule.clone(), index, self.now + 3.0));
                }
            }
            tool_hot |= ui.ctx.input.hover(&xr);
            tip_on(
                ui,
                xr,
                if arming {
                    "Click again to delete this rule"
                } else {
                    "Delete rule"
                },
            );
        }
        flat::hairline(
            ui,
            r.x,
            r.bottom() - 1.0,
            r.w,
            mix(pal.btn_bord, pal.ground, 0.4),
        );
        if dragged {
            flat::edge(ui, r.inset(1.0), 2.0, pal.teal);
        }
        if changed {
            return true;
        }

        // The whole row: a press and let go edits it, a press and pull drags it, a right-click
        // opens its menu.
        let h = ui.hit(&format!("rule {index}"), r, true);
        if h.click && self.drag.is_none() {
            self.row_press = Some((index, gi, ui.ctx.input.mouse));
        }
        if h.right {
            self.popup = Some(Popup::RuleMenu {
                index,
                at: ui.ctx.input.mouse,
            });
        }
        if let Some((pi, pgi, at)) = self.row_press {
            if pi == index {
                let (mx, my) = ui.ctx.input.mouse;
                let moved = ((mx - at.0).powi(2) + (my - at.1).powi(2)).sqrt();
                if ui.ctx.input.down[0] && moved >= ui.px(6.0) && !filtering && self.drag.is_none()
                {
                    self.drag = Some(Drag {
                        index,
                        state: rule.state.clone(),
                        from_gi: pgi,
                        gap: pgi,
                        fresh: true,
                    });
                    self.row_press = None;
                } else if !ui.ctx.input.down[0] {
                    self.row_press = None;
                    if r.contains(mx, my) && !self.drag_swallow_click {
                        self.open_editor(Some(index), rule);
                        return false;
                    }
                }
            }
        }
        if hot && !tool_hot && !caret_hot && (folded || cut) && self.drag.is_none() {
            self.rule_tooltip(ui, &rule, index, gi);
        }
        false
    }

    /// A rule's name in bold on the line at `y`, cut at `max_x`. Whether it was cut.
    #[allow(clippy::too_many_arguments)]
    fn draw_name(
        &self,
        ui: &mut Ui<'_, '_, '_>,
        x: f32,
        y: f32,
        line_h: f32,
        max_x: f32,
        name: &str,
        fade: bool,
    ) -> bool {
        let pal = Pal::of(&ui.t);
        let colour = if fade {
            faded(pal.text_dim)
        } else {
            pal.text_dim
        };
        let bold = ui.style(Face::NarrowBold11, colour, 0.0);
        let room = max_x - x;
        if room <= ui.px(10.0) {
            return true;
        }
        let shown = fit(ui, &bold, name, room);
        ui.text(bold, x, y, line_h, &shown);
        shown != name
    }

    /// Pieces of text from `x`, cut at `max_x`. Whether something was cut.
    #[allow(clippy::too_many_arguments)]
    fn draw_segs(
        &self,
        ui: &mut Ui<'_, '_, '_>,
        x: f32,
        y: f32,
        line_h: f32,
        max_x: f32,
        segs: &[MetaSeg],
        fade: bool,
    ) -> bool {
        let pal = Pal::of(&ui.t);
        let mut x = x;
        for s in segs {
            if s.text.is_empty() {
                continue;
            }
            let c = self.tone_colour(&pal, s.tone);
            let style = ui.style(Face::Narrow10, if fade { faded(c) } else { c }, 0.0);
            let tw = ui.measure(&style, &s.text);
            if x + tw > max_x {
                if max_x - x > ui.px(10.0) {
                    let shown = fit(ui, &style, &s.text, max_x - x);
                    ui.text(style, x, y, line_h, &shown);
                }
                return true;
            }
            ui.text(style, x, y, line_h, &s.text);
            x += tw;
        }
        false
    }

    /// One line of a rule in full: guides for its nesting, its and / or, its text.
    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &self,
        ui: &mut Ui<'_, '_, '_>,
        col_x: f32,
        y: f32,
        line_h: f32,
        max_x: f32,
        slot_w: f32,
        line: &MetaLine,
        fade: bool,
    ) -> bool {
        let pal = Pal::of(&ui.t);
        for k in 0..line.depth {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few levels.
            let gx = col_x + k as f32 * slot_w + ui.px(4.0);
            ui.fill(
                Rect::new(gx, y - 1.0, 1.0, line_h),
                mix(pal.btn_bord, pal.ground, 0.4),
            );
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few levels.
        let mut x = col_x + line.depth as f32 * slot_w;
        if line.slot {
            if !line.join.is_empty() {
                let c = if fade { faded(pal.faint) } else { pal.faint };
                let style = ui.style(Face::Narrow10, c, 0.0);
                let jw = ui.measure(&style, &line.join);
                ui.text(style, x + slot_w - ui.px(4.0) - jw, y, line_h, &line.join);
            }
            x += slot_w;
        }
        self.draw_segs(ui, x, y, line_h, max_x, &line.segs, fade)
    }

    /// All of a rule, for a rule folded or cut.
    fn rule_tooltip(&self, ui: &mut Ui<'_, '_, '_>, rule: &MetaRuleDto, index: usize, gi: usize) {
        let mut lines: Vec<String> = Vec::new();
        let place = format!(
            "{}  ·  rule {}{}",
            rule.state,
            gi + 1,
            if rule.enabled { "" } else { "  ·  disabled" }
        );
        let title = if rule.name.is_empty() {
            place
        } else {
            lines.push(place);
            rule.name.clone()
        };
        let indent = |l: &MetaLine| -> String {
            let pad = "    ".repeat(l.depth);
            let join = if l.slot && !l.join.is_empty() {
                format!("{} ", l.join)
            } else if l.slot {
                "    ".to_owned()
            } else {
                String::new()
            };
            format!("   {pad}{join}{}", l.plain())
        };
        lines.push("If".to_owned());
        for l in self.cond_lines.get(index).into_iter().flatten() {
            lines.push(indent(l));
        }
        lines.push("Do".to_owned());
        for l in self.act_lines.get(index).into_iter().flatten() {
            lines.push(indent(l));
        }
        lines.push("Click to edit, drag to move, right-click for more.".to_owned());
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        ui.tip(&title, &refs);
    }

    // =====================================================================
    //  Dragging a rule
    // =====================================================================

    /// After the rows: the gap under the pointer among the dragged rule's state, the teal line
    /// there, a tooltip, and on letting go the move.
    fn drag_update(&mut self, ui: &mut Ui<'_, '_, '_>, list: Rect, slots: &[(usize, f32, f32)]) {
        let pal = Pal::of(&ui.t);
        let Some(mut d) = self.drag.clone() else {
            if !ui.ctx.input.down[0] {
                self.drag_swallow_click = false;
            }
            return;
        };
        self.drag_swallow_click = true;
        if ui.ctx.input.take_key(vk::ESCAPE)
            || d.index >= self.data.rules.len()
            || !self.filter.is_empty()
        {
            self.drag = None;
            return;
        }
        if d.fresh {
            d.fresh = false;
            self.drag = Some(d);
            return;
        }
        let my = ui.ctx.input.mouse.1;
        let count = slots.len();
        if count > 0 {
            d.gap = slots
                .iter()
                .position(|(_, t, b)| my < (t + b) / 2.0)
                .unwrap_or(count);
        }
        let to = if d.gap > d.from_gi { d.gap - 1 } else { d.gap };
        if count > 0 && to != d.from_gi {
            let y = if d.gap < count {
                slots[d.gap].1
            } else {
                slots[count - 1].2
            };
            ui.fill(
                Rect::new(
                    list.x + ui.px(2.0),
                    y - ui.px(1.25),
                    list.w - ui.px(4.0),
                    ui.px(2.5),
                ),
                pal.teal,
            );
            flat::fill(
                ui,
                Rect::new(list.x + ui.px(2.0), y - ui.px(4.0), ui.px(8.0), ui.px(8.0)),
                4.0,
                pal.teal,
            );
        }
        let rule = &self.data.rules[d.index];
        let what = if rule.name.is_empty() {
            self.cond_compact
                .get(d.index)
                .map_or_else(|| "Rule".to_owned(), |c| MetaRowText::plain(c))
        } else {
            rule.name.clone()
        };
        let where_to = if count == 0 || to == d.from_gi {
            format!("Drop to leave it at {}", d.from_gi + 1)
        } else {
            format!("Move to {} of {count} in {}", to + 1, d.state)
        };
        ui.clear_tip();
        ui.tip(&what, &[&where_to]);
        if ui.ctx.input.down[0] {
            self.drag = Some(d);
        } else {
            self.drag = None;
            self.drag_swallow_click = false;
            if count > 0 && to != d.from_gi {
                #[allow(clippy::cast_possible_wrap)] // LINT-OK: a state's rules.
                let steps = to as isize - d.from_gi as isize;
                self.move_by(d.index, steps);
            }
        }
    }

    /// Moves a rule `steps` places within its state, one move up or down at a time.
    fn move_by(&mut self, index: usize, steps: isize) {
        let dir = steps.signum();
        let mut index = index;
        for _ in 0..steps.unsigned_abs() {
            let Some(partner) = MetaVocabulary::swap_partner(&self.data.rules, index, dir) else {
                break;
            };
            if !self.move_rule(index, dir) {
                break;
            }
            index = partner;
        }
        self.rebuild_caches();
    }

    // =====================================================================
    //  Menus
    // =====================================================================

    pub(super) fn rule_menu(&mut self, ui: &mut Ui<'_, '_, '_>, i: usize, at: (f32, f32)) -> Rect {
        let Some(rule) = self.data.rules.get(i).cloned() else {
            self.popup = None;
            return Rect::new(at.0, at.1, 0.0, 0.0);
        };
        let pal = Pal::of(&ui.t);
        let can_move = self.filter.is_empty();
        let up = can_move && MetaVocabulary::swap_partner(&self.data.rules, i, -1).is_some();
        let down = can_move && MetaVocabulary::swap_partner(&self.data.rules, i, 1).is_some();
        let folds = self.folds(i);
        let folded = self.is_folded(i);
        let mut rows = vec![
            Some((Glyph::PencilSimple, "Edit rule".to_owned(), true, None)),
            Some((
                Glyph::TextAa,
                if rule.name.is_empty() {
                    "Name..."
                } else {
                    "Rename..."
                }
                .to_owned(),
                true,
                None,
            )),
        ];
        if folds {
            rows.push(Some(if folded {
                (Glyph::CaretDown, "Show all of it".to_owned(), true, None)
            } else {
                (Glyph::CaretRight, "Fold to one line".to_owned(), true, None)
            }));
        }
        rows.push(Some(if rule.enabled {
            (Glyph::Square, "Disable".to_owned(), true, None)
        } else {
            (Glyph::CheckSquare, "Enable".to_owned(), true, None)
        }));
        rows.push(None);
        rows.push(Some((Glyph::ArrowUp, "Move up".to_owned(), up, None)));
        rows.push(Some((Glyph::ArrowDown, "Move down".to_owned(), down, None)));
        rows.push(Some((Glyph::Copy, "Duplicate".to_owned(), true, None)));
        rows.push(None);
        rows.push(Some((
            Glyph::Trash,
            "Delete rule".to_owned(),
            true,
            Some(pal.danger),
        )));
        let (r, chosen) = Self::menu(ui, "rule menu", at, &rows);
        let Some(c) = chosen else {
            return r;
        };
        self.popup = None;
        let c = if c >= 2 && !folds { c + 1 } else { c };
        let mut changed = false;
        match c {
            0 => self.open_editor(Some(i), rule),
            1 => {
                self.open_editor(Some(i), rule);
                self.focus_rule_name = true;
            }
            2 => self.set_folded(i, !folded),
            3 => {
                let on = !rule.enabled;
                self.data.rules[i].enabled = on;
                self.send_edit(MetaCmd::SetRuleEnabled(i, on));
            }
            5 => changed = self.move_rule(i, -1),
            6 => changed = self.move_rule(i, 1),
            7 => changed = self.duplicate(i),
            9 => changed = self.delete(i),
            _ => {}
        }
        if changed {
            self.rebuild_caches();
        }
        r
    }

    pub(super) fn state_menu(&mut self, ui: &mut Ui<'_, '_, '_>, s: &str, at: (f32, f32)) -> Rect {
        let current = self.is_current(s);
        let rows = vec![
            Some((Glyph::Play, "Make current state".to_owned(), !current, None)),
            Some((Glyph::Plus, format!("New rule in {s}"), true, None)),
            None,
            Some((Glyph::CaretRight, "Fold its rules".to_owned(), true, None)),
            Some((
                Glyph::CaretDown,
                "Show its rules in full".to_owned(),
                true,
                None,
            )),
            None,
            Some((
                Glyph::ArrowsIn,
                "Collapse the others".to_owned(),
                true,
                None,
            )),
            Some((Glyph::ArrowsOut, "Expand all states".to_owned(), true, None)),
        ];
        let (r, chosen) = Self::menu(ui, "state menu", at, &rows);
        let Some(c) = chosen else {
            return r;
        };
        self.popup = None;
        match c {
            0 => self.set_state(s),
            1 => {
                let rule = MetaRuleDto {
                    state: s.to_owned(),
                    action: 1,
                    ..MetaRuleDto::default()
                };
                self.open_editor(None, rule);
            }
            3 => self.set_state_folded(s, true),
            4 => self.set_state_folded(s, false),
            6 => {
                let others: Vec<String> = self
                    .groups
                    .iter()
                    .map(|(g, _)| g.clone())
                    .filter(|g| g != s)
                    .collect();
                self.collapsed.extend(others);
                self.collapsed.remove(s);
            }
            7 => self.collapsed.clear(),
            _ => {}
        }
        r
    }

    /// Sends the meta to state `s`, which starts its clock again.
    pub(super) fn set_state(&mut self, s: &str) {
        self.data.current_state = s.to_owned();
        self.send(MetaCmd::SetState(s.to_owned()));
        self.clock.state_set(self.now);
    }

    // =====================================================================
    //  Rule commands
    // =====================================================================

    fn move_rule(&mut self, index: usize, direction: isize) -> bool {
        let Some(other) = MetaVocabulary::swap_partner(&self.data.rules, index, direction) else {
            return false;
        };
        self.send_edit(if direction < 0 {
            MetaCmd::MoveUp(index)
        } else {
            MetaCmd::MoveDown(index)
        });
        self.data.rules.swap(index, other);
        true
    }

    fn duplicate(&mut self, index: usize) -> bool {
        let Some(rule) = self.data.rules.get(index).cloned() else {
            return false;
        };
        self.send_edit(MetaCmd::DuplicateRule {
            index,
            rule: rule.clone(),
            keep_name: false,
        });
        let at = (index + 1).min(self.data.rules.len());
        self.data.rules.insert(at, rule);
        true
    }

    fn delete(&mut self, index: usize) -> bool {
        if index >= self.data.rules.len() {
            return false;
        }
        self.send_edit(MetaCmd::DeleteRule(index));
        self.data.rules.remove(index);
        self.confirm_delete = None;
        true
    }

    // =====================================================================
    //  Bottom bar
    // =====================================================================

    /// State: [current state v]\[target\]       [+ New Rule]
    fn bottom_bar(&mut self, ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32) {
        let pal = Pal::of(&ui.t);
        let label = ui.style(Face::Narrow10, pal.mute, 0.0);
        let label_w = ui.text(label, x, y, ui.px(24.0), "State:");
        let new_w = self.btn_w(ui, Some(Glyph::Plus), "New Rule", 0.0);
        let rule_x = x + w - new_w;
        let go_w = ui.px(24.0);
        let pick_x = x + label_w + ui.px(4.0);
        let pick_w = (rule_x - ui.px(4.0) - go_w - ui.px(4.0) - pick_x).max(ui.px(40.0));
        let in_state = self
            .clock
            .known()
            .then(|| MetaStateClock::format(self.clock.seconds_in_state(self.now)));
        let current = self.data.current_state.clone();
        let picks = self.state_picks.clone();
        let sel = super::index_of(&picks, &current);
        let pr = Rect::new(pick_x, y + ui.px(1.0), pick_w, ui.px(22.0));
        if let Some((chosen, is_new)) = self.state_picker(
            ui,
            "current state",
            &current,
            &picks,
            sel,
            pr,
            in_state.as_deref(),
        ) {
            if is_new {
                self.create_state(&chosen, true);
            }
            self.set_state(&chosen);
        }
        if let Some(t) = &in_state {
            if self.naming.as_deref() != Some("current state") {
                tip_on(
                    ui,
                    pr,
                    &format!("The meta's current state. It has been in it for {t}."),
                );
            }
        }
        let can_go = self.has_rules_in(&current);
        let gr = Rect::new(
            pick_x + pick_w + ui.px(4.0),
            y + ui.px(1.0),
            go_w,
            ui.px(22.0),
        );
        if self.icon_button(
            ui,
            "show current state",
            gr,
            Glyph::Crosshair,
            13.0,
            off_unless(Look::Plain, can_go),
        ) {
            self.scroll_to_state = Some(current.clone());
            if !self.filter.is_empty() && !self.state_has_hits(&current) {
                self.filter_text.clear();
                self.set_filter("");
            }
        }
        tip_on(
            ui,
            gr,
            if can_go {
                "Show the current state in the list"
            } else {
                "The current state has no rules"
            },
        );
        let nr = Rect::new(rule_x, y, new_w, ui.px(24.0));
        if self.button(ui, "new rule", nr, Some(Glyph::Plus), "New Rule", Look::Lit) {
            let rule = MetaRuleDto {
                state: current,
                action: 1,
                ..MetaRuleDto::default()
            };
            self.open_editor(None, rule);
        }
        tip_on(
            ui,
            nr,
            "A new rule in the current state. It is added once its condition and action are filled in.",
        );
    }

    fn state_has_hits(&self, state: &str) -> bool {
        self.groups.iter().any(|(s, m)| {
            same(s, state)
                && m.iter()
                    .any(|&i| self.filter_hit.get(i).copied().unwrap_or(false))
        })
    }
}

/// The condition and action text's width in a row `row_w` wide.
fn text_width(ui: &Ui<'_, '_, '_>, row_w: f32, gutter_w: f32) -> f32 {
    (row_w - gutter_w - ui.px(4.0)).max(ui.px(40.0))
}
