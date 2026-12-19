//! The Meta panel's rule editor and its state pickers, RynthCore's MetaFace.Editor:
//!
//! ```text
//!   [<- Back]  Edit rule                                    Saved
//!   State: [Combat                                       v]
//!   Name:  [Optional: a name to find this rule by         ]
//!   +- Conditions ------ [+ Add] -+  +- Actions --------- [+ Add] -+
//!   | [Landblock ==            v] |  | [Chat Command           v] |
//!   | [A9B40000     ][Set current] |  | [/say hello               ] |
//!   +-----------------------------+  +-----------------------------+
//!   [Revert]                                          [Delete rule]
//! ```
//!
//! Conditions and Actions sit side by side, each scrolling on its own, and stack in a narrow panel.
//! An All, Any or Not, and a Do All, is a box in its colour round its picker and what is in it.
//! Every change saves 0.75 s after the last one, never while a box is typed in, and at once on
//! Back, on closing the panel and on a meta switch. A new rule is added once its condition and
//! action are filled in.
//!
//! Every state picker ends with "+ New state...", which turns it into a name box. A state lives
//! while a rule uses it, so a new state is never left empty: the rule's own picker moves this rule
//! into it, and the others add an empty Never to None rule in it at once.

use pyreal_rynthai_panel::flat::{self, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::mix;
use pyreal_rynthai_panel::ui::{Face, Ui};
use pyreal_ui_kit::draw::Argb;

use super::model::editing::{MetaRuleEdit, MetaStateName};
use super::model::location::MetaLocation;
use super::model::vocab::MetaVocabulary;
use super::{box_id, fit, index_of, off_unless, same, tip_on, BoxLook, MetaFace, Pal, View};
use crate::draw::Rect;
use crate::ui::panels::automation::{MetaCmd, MetaRuleDto};

/// Under this width Conditions and Actions stack.
const SIDE_BY_SIDE_MIN_WIDTH: f32 = 400.0;
const CARD_INSET: f32 = 9.0;
const CARD_PAD_R: f32 = 5.0;
const CARD_PAD_T: f32 = 5.0;
const CARD_PAD_B: f32 = 4.0;
const NEW_STATE_ENTRY: &str = "+ New state...";

/// The file a save to the meta at `path` writes: a .met is saved as the .af beside it.
fn edit_file_of(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else if path.to_lowercase().ends_with(".met") {
        format!("{}.af", &path[..path.len() - 4])
    } else {
        path.to_owned()
    }
}

/// A group's colour: All and Do All the accent, Any the highlight, Not the muted words.
fn group_colour(pal: &Pal, kind: i32, action: bool) -> Argb {
    if action {
        return pal.teal;
    }
    match kind {
        MetaRuleEdit::ANY => pal.amber,
        MetaRuleEdit::NOT => pal.mute,
        _ => pal.teal,
    }
}

/// A group box's fill: the window's ground tinted by its colour.
fn group_tint(pal: &Pal, kind: i32, action: bool) -> Argb {
    mix(pal.ground, group_colour(pal, kind, action), 0.12)
}

/// What a nested group's line says after its picker.
fn group_words(kind: i32) -> &'static str {
    match kind {
        MetaRuleEdit::ALL => "all of the conditions inside",
        MetaRuleEdit::ANY => "any of the conditions inside",
        _ => "true while the condition inside is false",
    }
}

fn set_condition(c: &mut MetaRuleDto, picked: i32) {
    c.condition = picked;
    if !MetaVocabulary::is_composite_condition(picked) {
        c.children.clear();
    } else if picked == MetaRuleEdit::NOT && c.children.len() > 1 {
        c.children.truncate(1);
    }
}

fn names(action: bool) -> Vec<String> {
    if action {
        MetaVocabulary::ACTION_NAMES
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    } else {
        MetaVocabulary::CONDITION_NAMES
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }
}

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)] // LINT-OK: a list's rows.
fn as_kind(i: usize) -> i32 {
    i as i32
}

fn as_row(k: i32) -> Option<usize> {
    usize::try_from(k).ok()
}

impl MetaFace {
    // =====================================================================
    //  Open, save, leave
    // =====================================================================

    pub(super) fn open_editor(&mut self, index: Option<usize>, rule: MetaRuleDto) {
        self.flush_edit();
        self.edit_index = index;
        self.edit_file = edit_file_of(&self.data.current_path);
        self.edit_original = index.map(|_| rule.clone());
        self.last_saved = index.map(|_| rule.clone());
        self.edit_rule = rule;
        self.autosave.clear();
        self.edit_confirm_delete = false;
        self.edit_typing = false;
        self.column_scroll = [0.0; 2];
        self.focus = 0;
        self.cancel_naming();
        self.view = View::Editor;
    }

    /// Another meta was loaded while a rule was open: the rule's place means nothing in it, so the
    /// editor closes without saving into it.
    pub(super) fn editor_guard(&mut self) {
        if same(&self.edit_file, &edit_file_of(&self.data.current_path)) {
            return;
        }
        let lost = self.autosave.dirty();
        self.autosave.clear();
        self.cancel_naming();
        self.view = View::List;
        self.list_note = if lost {
            "Another meta was loaded while you edited a rule, so your last change to it was not saved."
        } else {
            "Another meta was loaded, so the rule editor closed."
        }
        .to_owned();
        self.list_note_at = self.now;
    }

    fn leave_editor(&mut self) {
        self.flush_edit();
        self.cancel_naming();
        self.focus = 0;
        self.view = View::List;
    }

    /// Saves a pending edit now: Back, the panel shut, a meta switch.
    pub(super) fn flush_edit(&mut self) {
        if self.view == View::Editor && self.autosave.dirty() {
            self.commit_edit();
        }
    }

    /// Sends the edited rule: added the first time for a new rule, then updated.
    pub(super) fn commit_edit(&mut self) {
        if !same(&self.edit_file, &edit_file_of(&self.data.current_path)) {
            self.editor_guard();
            return;
        }
        if !self.autosave.take() {
            return;
        }
        let mut send = self.edit_rule.clone();
        send.name = send.name.trim().to_owned();
        let mut plain = send.clone();
        MetaRuleEdit::strip_loaded_marker(&mut plain);
        MetaRuleEdit::strip_loaded_marker(&mut self.edit_rule);
        if let Some(i) = self.edit_index {
            // Commands find rules by place: find this one again in case the view moved it.
            let i = match &self.last_saved {
                Some(s) => MetaRuleEdit::locate(&self.data.rules, s, Some(i)).unwrap_or(i),
                None => i,
            };
            self.edit_index = Some(i);
            self.send_edit(MetaCmd::UpdateRule {
                index: i,
                rule: send,
                keep_name: false,
            });
            if let Some(r) = self.data.rules.get_mut(i) {
                *r = plain.clone();
            }
        } else {
            self.edit_index = Some(self.data.rules.len());
            self.send_edit(MetaCmd::AddRule(send));
            self.data.rules.push(plain.clone());
        }
        self.last_saved = Some(plain);
        self.rebuild_caches();
    }

    fn delete_edited_rule(&mut self) {
        self.autosave.clear();
        if let Some(i) = self.edit_index {
            let index = match &self.last_saved {
                Some(s) => MetaRuleEdit::locate(&self.data.rules, s, Some(i)),
                None => Some(i),
            };
            if let Some(index) = index.filter(|&x| x < self.data.rules.len()) {
                self.send_edit(MetaCmd::DeleteRule(index));
                self.data.rules.remove(index);
                self.rebuild_caches();
            }
        }
        self.cancel_naming();
        self.focus = 0;
        self.view = View::List;
    }

    // =====================================================================
    //  Editor view
    // =====================================================================

    #[allow(clippy::too_many_lines)]
    pub(super) fn editor_view(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let pal = Pal::of(&ui.t);
        self.edit_changed = false;
        self.typing_now = false;
        let (x, top, w) = (area.x, area.y, area.w);
        let h22 = ui.px(22.0);

        // [<- Back]  New rule or Edit rule                Saved
        let (bg, back) = if self.rule_only {
            (Glyph::X, "Close")
        } else {
            (Glyph::ArrowLeft, "Back")
        };
        let back_w = self.btn_w(ui, Some(bg), back, 60.0);
        let br = Rect::new(x, top, back_w, h22);
        if self.button(ui, "back", br, Some(bg), back, Look::Plain) {
            self.leave_editor();
            return;
        }
        tip_on(
            ui,
            br,
            if self.rule_only {
                "Save this rule and close the window"
            } else {
                "Save this rule and go back to the rule list"
            },
        );
        let ind_w = self.save_indicator_width(ui, true);
        let tx = x + back_w + ui.px(8.0);
        let name = self.edit_rule.name.trim().to_owned();
        let title = if self.edit_index.is_none() {
            "New rule".to_owned()
        } else if !name.is_empty() {
            name
        } else {
            "Edit rule".to_owned()
        };
        let bold = ui.style(Face::NarrowBold11, pal.teal, 0.0);
        let shown = fit(
            ui,
            &bold,
            &title,
            (x + w - ind_w - ui.px(8.0) - tx).max(ui.px(10.0)),
        );
        ui.text(bold, tx, top, h22, &shown);
        self.save_indicator(ui, Rect::new(x + w - ind_w, top, ind_w, h22));

        // State: [picker]
        let mut y = top + ui.px(26.0);
        let label = ui.style(Face::Narrow10, pal.mute, 0.0);
        let lw = ui
            .measure(&label, "State:")
            .max(ui.measure(&label, "Name:"))
            + ui.px(6.0);
        ui.text(label, x, y, h22, "State:");
        let state = self.edit_rule.state.clone();
        let picks = self.state_picks.clone();
        let sel = index_of(&picks, &state);
        if let Some((s, _)) = self.state_picker(
            ui,
            "rule state",
            &state,
            &picks,
            sel,
            Rect::new(x + lw, y, w - lw, h22),
            None,
        ) {
            if s != self.edit_rule.state {
                // A new state is made by moving this rule into it.
                self.edit_rule.state = s;
                self.edit_changed = true;
            }
        }
        y += h22 + self.problem_line(ui, "rule state", x + lw, y + h22, w - lw) + ui.px(4.0);

        // Name: [optional]
        ui.text(label, x, y, h22, "Name:");
        self.name_box(ui, Rect::new(x + lw, y, w - lw, h22));
        y += h22 + ui.px(6.0);

        // Conditions | Actions
        let footer_h = ui.px(24.0);
        let cols_h = (top + area.h - y - footer_h - ui.px(6.0)).max(ui.px(60.0));
        if w >= ui.px(SIDE_BY_SIDE_MIN_WIDTH) {
            let cw = (w - ui.px(6.0)) * 0.5;
            self.column(ui, Rect::new(x, y, cw, cols_h), false);
            self.column(
                ui,
                Rect::new(x + cw + ui.px(6.0), y, w - cw - ui.px(6.0), cols_h),
                true,
            );
        } else {
            let ch = (cols_h - ui.px(6.0)) * 0.5;
            self.column(ui, Rect::new(x, y, w, ch), false);
            self.column(
                ui,
                Rect::new(x, y + ch + ui.px(6.0), w, cols_h - ch - ui.px(6.0)),
                true,
            );
        }
        if self.view != View::Editor {
            return;
        }
        self.editor_footer(ui, x, y + cols_h + ui.px(6.0), w, footer_h);
        if self.edit_changed {
            self.autosave.changed(self.now);
            self.edit_confirm_delete = false;
        }
        self.edit_typing = self.typing_now;
    }

    /// A bordered column: a header with its title and "+ Add", over a body that scrolls.
    fn column(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect, actions: bool) {
        let pal = Pal::of(&ui.t);
        let hh = ui.px(24.0);
        flat::fill(ui, r, 3.0, pal.panel_bg);
        flat::fill(ui, Rect::new(r.x, r.y, r.w, hh), 3.0, pal.head);
        flat::edge(ui, r, 3.0, pal.btn_bord);
        let bold = ui.style(Face::NarrowBold11, pal.amber, 0.0);
        ui.text(
            bold,
            r.x + ui.px(7.0),
            r.y,
            hh,
            if actions { "Actions" } else { "Conditions" },
        );
        let can_add = actions || MetaRuleEdit::can_add_condition(&self.edit_rule);
        let add_w = self.btn_w(ui, Some(Glyph::Plus), "Add", 52.0);
        let ar = Rect::new(
            r.right() - add_w - ui.px(3.0),
            r.y + ui.px(2.0),
            add_w,
            hh - ui.px(4.0),
        );
        let name = if actions {
            "actions add"
        } else {
            "conditions add"
        };
        if self.button(
            ui,
            name,
            ar,
            Some(Glyph::Plus),
            "Add",
            off_unless(Look::Plain, can_add),
        ) {
            if actions {
                MetaRuleEdit::add_action(&mut self.edit_rule);
            } else {
                MetaRuleEdit::add_condition(&mut self.edit_rule);
            }
            self.edit_changed = true;
        }
        let c = self.edit_rule.condition;
        tip_on(
            ui,
            ar,
            if actions {
                if self.edit_rule.action == MetaRuleEdit::DO_ALL {
                    "Add one more action"
                } else {
                    "Add another action under All. This one and the new one run in order."
                }
            } else if !can_add {
                "A Not has one condition"
            } else if matches!(c, MetaRuleEdit::ALL | MetaRuleEdit::ANY | MetaRuleEdit::NOT) {
                "Add one more condition"
            } else {
                "Add another condition under All. The rule fires when all of them are true."
            },
        );

        let body = Rect::new(
            r.x + ui.px(5.0),
            r.y + hh + ui.px(4.0),
            (r.w - ui.px(10.0)).max(ui.px(10.0)),
            (r.h - hh - ui.px(8.0)).max(ui.px(10.0)),
        );
        let k = usize::from(actions);
        let mut scroll = self.column_scroll[k];
        let bar = flat::scroll(
            ui,
            if actions {
                "actions scroll"
            } else {
                "conditions scroll"
            },
            body,
            self.column_h[k],
            &mut scroll,
        );
        self.column_scroll[k] = scroll;
        let cw = (body.w - bar - ui.px(2.0)).max(ui.px(40.0));
        ui.flush_text();
        ui.p.list.push_clip(body);
        let mark = ui.p.list.quads.len();
        self.backs.clear();
        self.drawing_state.clone_from(&self.edit_rule.state);
        let mut rule = std::mem::take(&mut self.edit_rule);
        let y0 = body.y - scroll;
        let end = if actions {
            self.actions_body(ui, &mut rule, body.x, y0, cw)
        } else {
            self.conditions_body(ui, &mut rule, body.x, y0, cw)
        };
        self.edit_rule = rule;
        self.column_h[k] = end - y0;
        ui.flush_text();
        // The boxes go under the rows: outer boxes first, each list's stripes over its box.
        let drawn = ui.p.list.quads.len();
        let mut backs = std::mem::take(&mut self.backs);
        backs.sort_by_key(|b| b.4);
        for (b, fill, border, bar_colour, _) in &backs {
            if *fill != 0 {
                if *border != 0 {
                    flat::fill(ui, *b, 4.0, *fill);
                } else {
                    ui.fill(*b, *fill);
                }
            }
            if *bar_colour != 0 {
                flat::fill(ui, Rect::new(b.x, b.y, ui.px(3.0), b.h), 2.0, *bar_colour);
            }
            if *border != 0 {
                flat::edge(ui, *b, 4.0, *border);
            }
        }
        let under: Vec<_> = ui.p.list.quads.drain(drawn..).collect();
        ui.p.list.quads.splice(mark..mark, under);
        ui.p.list.pop_clip();
    }

    fn conditions_body(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: &mut MetaRuleDto,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let card = MetaVocabulary::is_composite_condition(r.condition);
        let (ix, mut y, iw) = self.card_open(ui, card, x, y, w);
        let top = y - if card { ui.px(CARD_PAD_T) } else { 0.0 };
        let all = names(false);
        let shown = MetaVocabulary::condition_name(r.condition);
        if let Some(p) = self.picker(
            ui,
            "condition",
            &shown,
            &all,
            as_row(r.condition),
            Rect::new(ix, y, iw, ui.px(22.0)),
            None,
            None,
        ) {
            let p = as_kind(p);
            if p != r.condition {
                set_condition(r, p);
                self.edit_changed = true;
            }
        }
        y += ui.px(22.0) + ui.px(4.0);
        let kind = r.condition;
        if !MetaVocabulary::is_composite_condition(kind) {
            y = self.condition_field(ui, "condition data", r, ix, y, iw, ui.px(22.0)) + ui.px(4.0);
            return self.card_close(ui, card, x, top, y, w, kind, false, 0);
        }
        let words = match kind {
            MetaRuleEdit::NOT => "Not is true while the condition inside is false",
            MetaRuleEdit::ALL => "All of these:",
            _ => "Any of these:",
        };
        y = Self::group_label(ui, ix, y, words, group_colour(&pal, kind, false));
        if r.children.is_empty() {
            y = Self::note(ui, ix, y, "None yet. Use + Add at the top right.");
        }
        let max = if kind == MetaRuleEdit::NOT {
            1
        } else {
            usize::MAX
        };
        y = self.sub_rules(ui, &mut r.children, false, 0, max, ix, y, iw, "cond");
        self.card_close(ui, card, x, top, y, w, kind, false, 0)
    }

    fn actions_body(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        r: &mut MetaRuleDto,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let card = MetaVocabulary::is_all_action(r.action);
        let (ix, mut y, iw) = self.card_open(ui, card, x, y, w);
        let top = y - if card { ui.px(CARD_PAD_T) } else { 0.0 };
        let all = names(true);
        let shown = MetaVocabulary::action_name(r.action);
        if let Some(p) = self.picker(
            ui,
            "action",
            &shown,
            &all,
            as_row(r.action),
            Rect::new(ix, y, iw, ui.px(22.0)),
            None,
            None,
        ) {
            let p = as_kind(p);
            if p != r.action {
                r.action = p;
                if !MetaVocabulary::is_all_action(p) {
                    r.action_children.clear();
                }
                self.edit_changed = true;
            }
        }
        y += ui.px(22.0) + ui.px(4.0);
        if !MetaVocabulary::is_all_action(r.action) {
            y = self.action_field(ui, "action data", r, ix, y, iw, ui.px(22.0), true) + ui.px(4.0);
            return self.card_close(ui, card, x, top, y, w, MetaRuleEdit::DO_ALL, true, 0);
        }
        y = Self::group_label(
            ui,
            ix,
            y,
            "All of these, in order:",
            group_colour(&pal, MetaRuleEdit::DO_ALL, true),
        );
        if r.action_children.is_empty() {
            y = Self::note(ui, ix, y, "None yet. Use + Add at the top right.");
        }
        y = self.sub_rules(
            ui,
            &mut r.action_children,
            true,
            0,
            usize::MAX,
            ix,
            y,
            iw,
            "act",
        );
        self.card_close(ui, card, x, top, y, w, MetaRuleEdit::DO_ALL, true, 0)
    }

    /// Starts a box at `y` when `card`: where its rows go and how wide they are.
    fn card_open(
        &self,
        ui: &Ui<'_, '_, '_>,
        card: bool,
        x: f32,
        y: f32,
        w: f32,
    ) -> (f32, f32, f32) {
        if card {
            (
                x + ui.px(CARD_INSET),
                y + ui.px(CARD_PAD_T),
                w - ui.px(CARD_INSET + CARD_PAD_R),
            )
        } else {
            (x, y, w)
        }
    }

    /// Ends a box from `top` to `y`, `w` wide, and keeps it to draw under its rows. The y under it.
    #[allow(clippy::too_many_arguments)]
    fn card_close(
        &mut self,
        ui: &Ui<'_, '_, '_>,
        card: bool,
        x: f32,
        top: f32,
        y: f32,
        w: f32,
        kind: i32,
        action: bool,
        depth: usize,
    ) -> f32 {
        if !card {
            return y;
        }
        let pal = Pal::of(&ui.t);
        let end = y - ui.px(4.0) + ui.px(CARD_PAD_B);
        let colour = group_colour(&pal, kind, action);
        self.backs.push((
            Rect::new(x, top, w, end - top),
            group_tint(&pal, kind, action),
            mix(colour, pal.ground, 0.5),
            colour,
            depth * 2,
        ));
        end + ui.px(3.0) + ui.px(4.0)
    }

    fn group_label(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, text: &str, colour: Argb) -> f32 {
        let style = ui.style(Face::Narrow9, colour, 0.0);
        let lh = ui.p.line_height(&style);
        ui.text(style, x, y, lh, text);
        y + lh + ui.px(4.0)
    }

    fn note(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, text: &str) -> f32 {
        let pal = Pal::of(&ui.t);
        let style = ui.style(Face::Narrow9, pal.mute, 0.0);
        let lh = ui.p.line_height(&style);
        ui.text(style, x, y, lh, text);
        y + lh + ui.px(4.0)
    }

    fn note_at(ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, h: f32, text: &str, colour: Argb) {
        let style = ui.style(Face::Narrow10, colour, 0.0);
        ui.text(style, x + ui.px(4.0), y, h, text);
    }

    /// The rule's name: optional, one line, saved as every other change.
    fn name_box(&mut self, ui: &mut Ui<'_, '_, '_>, r: Rect) {
        if self.focus_rule_name {
            self.focus = box_id("rule name");
            self.focus_rule_name = false;
        }
        let mut name = self.edit_rule.name.clone();
        let b = self.text_box(
            ui,
            "rule name",
            r,
            &mut name,
            BoxLook {
                hint: "An optional name to find this rule by",
                max: MetaRuleEdit::MAX_NAME_LENGTH,
                ..BoxLook::default()
            },
        );
        tip_on(
            ui,
            r,
            "Shown in bold over the rule in the list. In Compact it takes the place of the rule's condition.",
        );
        self.typing_now |= b.active;
        if b.edited {
            self.edit_rule.name = MetaRuleEdit::clean_name(&name);
            self.edit_changed = true;
        }
    }

    /// A text box bound to a rule's condition or action data, with a hint while it is empty.
    #[allow(clippy::too_many_arguments)]
    fn data_box(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        rule: &mut MetaRuleDto,
        action: bool,
        hint: &str,
        r: Rect,
    ) {
        let mut text = if action {
            rule.action_data.clone()
        } else {
            rule.condition_data.clone()
        };
        let b = self.text_box(
            ui,
            name,
            r,
            &mut text,
            BoxLook {
                hint,
                max: 2047,
                ..BoxLook::default()
            },
        );
        self.typing_now |= b.active;
        if b.edited {
            if action {
                rule.action_data = text;
            } else {
                rule.condition_data = text;
            }
            self.edit_changed = true;
        }
    }

    /// A condition's value at `y`: a text box, with Set current for a landblock or landcell, or a
    /// note when it takes nothing. The y under it.
    #[allow(clippy::too_many_arguments)]
    fn condition_field(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        c: &mut MetaRuleDto,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        if !MetaRuleEdit::condition_takes_data(c.condition) && c.condition_data.is_empty() {
            Self::note_at(ui, x, y, h, "Nothing to set.", pal.faint);
        } else if MetaLocation::takes_position(c.condition) {
            let full = self.btn_w(ui, Some(Glyph::MapPin), "Set current", 0.0);
            let bw = self
                .btn_w(ui, Some(Glyph::MapPin), "Set current", 70.0)
                .min(w * 0.5);
            let box_w = (w - bw - ui.px(4.0)).max(ui.px(30.0));
            let hint = MetaVocabulary::condition_hint(c.condition);
            self.data_box(ui, name, c, false, hint, Rect::new(x, y, box_w, h));
            let here = self
                .data
                .cell
                .filter(|&cell| cell != 0)
                .and_then(|cell| MetaLocation::text(c.condition, cell));
            let br = Rect::new(x + w - bw, y, bw, h);
            let label = if bw >= full { "Set current" } else { "" };
            if self.button(
                ui,
                &format!("{name} here"),
                br,
                Some(Glyph::MapPin),
                label,
                off_unless(Look::Plain, here.is_some()),
            ) {
                if let Some(h) = &here {
                    c.condition_data.clone_from(h);
                    self.edit_changed = true;
                }
            }
            tip_on(
                ui,
                br,
                &here.as_ref().map_or_else(
                    || {
                        "Your position isn't known right now. You are in portal space or not in the world."
                            .to_owned()
                    },
                    |h| format!("Set to where you are now, {h}."),
                ),
            );
        } else {
            let hint = MetaVocabulary::condition_hint(c.condition);
            let r = Rect::new(x, y, w, h);
            self.data_box(ui, name, c, false, hint, r);
            if c.condition == MetaRuleEdit::NO_KILLS_WITHIN_MINUTES {
                tip_on(ui, r, &MetaRuleEdit::no_kills_tooltip(&c.condition_data));
            }
        }
        y + h
    }

    /// An action's value at `y`: a state picker (Set and Call Meta State), the route picker
    /// (Embedded Nav Route), a text box or a note. The y under it.
    #[allow(clippy::too_many_arguments)]
    fn action_field(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        a: &mut MetaRuleDto,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        problem_line: bool,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let mut extra = 0.0;
        if matches!(a.action, 2 | 5) {
            let shown = if a.action_data.is_empty() {
                "Select state...".to_owned()
            } else {
                a.action_data.clone()
            };
            let states = self.states_only.clone();
            let sel = index_of(&states, &a.action_data);
            if let Some((target, is_new)) =
                self.state_picker(ui, name, &shown, &states, sel, Rect::new(x, y, w, h), None)
            {
                if is_new {
                    // An empty first rule keeps it.
                    self.create_state(&target, false);
                }
                if target != a.action_data {
                    a.action_data = target;
                    self.edit_changed = true;
                }
            }
            if problem_line {
                extra = self.problem_line(ui, name, x, y + h, w);
            }
        } else if a.action == MetaRuleEdit::EMBED_NAV {
            let route = MetaRuleEdit::route_name(&a.action_data).to_owned();
            let sel = index_of(&self.route_values, &route);
            let shown = if route.is_empty() {
                "Select route...".to_owned()
            } else {
                sel.map_or_else(|| route.clone(), |i| self.route_labels[i].clone())
            };
            let labels = self.route_labels.clone();
            let r = Rect::new(x, y, w, h);
            if let Some(p) = self.picker(ui, name, &shown, &labels, sel, r, None, None) {
                if self.route_values[p] != a.action_data {
                    a.action_data.clone_from(&self.route_values[p]);
                    self.edit_changed = true;
                }
            }
            if same(MetaVocabulary::PATROL_ROUTE, &route)
                && !MetaVocabulary::has_route(
                    &self.data.nav_files,
                    &self.data.embedded_nav_keys,
                    &route,
                )
            {
                tip_on(ui, r, "RynthAi's dungeon patrol, /ra dunnav-patrol, is a circular hunt through every room of the dungeon you're in. It needs no nav file and only works inside a dungeon.");
            }
        } else if !MetaRuleEdit::action_takes_data(a.action) && a.action_data.is_empty() {
            Self::note_at(ui, x, y, h, "Nothing to set.", pal.faint);
        } else {
            let hint = MetaVocabulary::action_hint(a.action);
            self.data_box(ui, name, a, true, hint, Rect::new(x, y, w, h));
        }
        y + h + extra
    }

    /// The parts of an All, Any or Not, nested up to four deep, or a Do All's steps in the order
    /// they run, each numbered with up and down. The y under them.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn sub_rules(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        subs: &mut Vec<MetaRuleDto>,
        action: bool,
        depth: usize,
        max_count: usize,
        x: f32,
        y: f32,
        w: f32,
        path: &str,
    ) -> f32 {
        let pal = Pal::of(&ui.t);
        let all = names(action);
        let narrow = w < ui.px(300.0);
        let (rh, xw, aw, child_indent) = (ui.px(20.0), ui.px(20.0), ui.px(16.0), ui.px(10.0));
        let mut y = y;
        let mut i = 0;
        while i < subs.len() {
            let here = format!("{path} {i}");
            let nests = !action
                && MetaVocabulary::is_composite_condition(subs[i].condition)
                && depth < MetaVocabulary::MAX_SUB_CONDITION_DEPTH;
            let (px, py, rw) = self.card_open(ui, nests, x, y, w);
            let card_top = y;
            let tools = xw + if action { 2.0 * (aw + ui.px(2.0)) } else { 0.0 };
            let lead = if action { ui.px(16.0) } else { 0.0 };
            let pick_w = if narrow {
                rw - tools - lead - ui.px(4.0)
            } else {
                (rw - tools - lead - ui.px(8.0)) * 0.45
            };
            if action {
                let step = (i + 1).to_string();
                let style = ui.style(Face::Narrow10, pal.faint, 0.0);
                let sw = ui.measure(&style, &step);
                ui.text(style, px + lead - ui.px(4.0) - sw, py, rh, &step);
            }
            let current = if action {
                subs[i].action
            } else {
                subs[i].condition
            };
            let shown = if action {
                MetaVocabulary::action_name(current)
            } else {
                MetaVocabulary::condition_name(current)
            };
            if let Some(p) = self.picker(
                ui,
                &format!("{here} type"),
                &shown,
                &all,
                as_row(current),
                Rect::new(px + lead, py, pick_w, rh),
                None,
                None,
            ) {
                let p = as_kind(p);
                if p != current {
                    if action {
                        subs[i].action = p;
                    } else {
                        set_condition(&mut subs[i], p);
                    }
                    self.edit_changed = true;
                }
            }
            let xr = Rect::new(px + rw - xw, py, xw, rh);
            let removed = self.icon_button(
                ui,
                &format!("{here} remove"),
                xr,
                Glyph::X,
                10.0,
                Look::Danger,
            );
            tip_on(
                ui,
                xr,
                if action {
                    "Remove this action"
                } else if nests {
                    "Remove this group and what is in it"
                } else {
                    "Remove this condition"
                },
            );
            let mut move_to = None;
            if action {
                let ax = px + rw - xw - ui.px(2.0) - 2.0 * (aw + ui.px(2.0));
                let look = Look::Plain;
                let ur = Rect::new(ax, py, aw, rh);
                if self.icon_button(
                    ui,
                    &format!("{here} up"),
                    ur,
                    Glyph::ArrowUp,
                    9.0,
                    off_unless(look, i > 0),
                ) {
                    move_to = Some(i - 1);
                }
                tip_on(ui, ur, "Run this action earlier");
                let dr = Rect::new(ax + aw + ui.px(2.0), py, aw, rh);
                if self.icon_button(
                    ui,
                    &format!("{here} down"),
                    dr,
                    Glyph::ArrowDown,
                    9.0,
                    off_unless(look, i + 1 < subs.len()),
                ) {
                    move_to = Some(i + 1);
                }
                tip_on(ui, dr, "Run this action later");
            }
            let mut row_h = rh;
            if nests {
                if !narrow {
                    Self::note_at(
                        ui,
                        px + pick_w + ui.px(6.0),
                        py,
                        rh,
                        group_words(subs[i].condition),
                        group_colour(&pal, subs[i].condition, false),
                    );
                }
            } else {
                let (vx, vy) = if narrow {
                    (px + lead + ui.px(12.0), py + rh + ui.px(2.0))
                } else {
                    (px + lead + pick_w + ui.px(4.0), py)
                };
                let vw = if narrow {
                    rw - lead - ui.px(12.0)
                } else {
                    rw - lead - pick_w - ui.px(4.0) - tools - ui.px(4.0)
                };
                if action {
                    self.action_field(
                        ui,
                        &format!("{here} data"),
                        &mut subs[i],
                        vx,
                        vy,
                        vw,
                        rh,
                        false,
                    );
                } else {
                    self.condition_field(ui, &format!("{here} data"), &mut subs[i], vx, vy, vw, rh);
                }
                if narrow {
                    row_h = rh * 2.0 + ui.px(2.0);
                }
                // Every other row a light shade, reaching halfway into the gaps.
                if i % 2 == 1 {
                    self.backs.push((
                        Rect::new(
                            px - ui.px(4.0),
                            py - ui.px(4.5),
                            rw + ui.px(7.0),
                            row_h + ui.px(9.0),
                        ),
                        pal.stripe,
                        0,
                        0,
                        depth * 2 + 1,
                    ));
                }
            }
            let mut ny = py + row_h + ui.px(5.0);
            if !removed && nests {
                let kind = subs[i].condition;
                if subs[i].children.is_empty() {
                    ny = Self::note(ui, px + child_indent, ny, "None yet. Use + Add below.");
                }
                let max = if kind == MetaRuleEdit::NOT {
                    1
                } else {
                    usize::MAX
                };
                let mut children = std::mem::take(&mut subs[i].children);
                ny = self.sub_rules(
                    ui,
                    &mut children,
                    false,
                    depth + 1,
                    max,
                    px + child_indent,
                    ny,
                    rw - child_indent,
                    &here,
                );
                subs[i].children = children;
            }
            let kind = subs[i].condition;
            y = self.card_close(ui, nests, x, card_top, ny, w, kind, false, depth + 1);
            if !nests {
                y = ny;
            }
            if removed {
                subs.remove(i);
                self.edit_changed = true;
                break;
            }
            if let Some(to) = move_to {
                subs.swap(i, to);
                self.edit_changed = true;
                break;
            }
            i += 1;
        }

        // A nested group has its own Add. The top level's is in the column's header.
        if depth == 0 || subs.len() >= max_count {
            return y;
        }
        let aw = self.btn_w(ui, Some(Glyph::Plus), "Add", 0.0) + ui.px(2.0);
        if self.button(
            ui,
            &format!("{path} add"),
            Rect::new(x, y, aw, ui.px(20.0)),
            Some(Glyph::Plus),
            "Add",
            Look::Plain,
        ) {
            subs.push(MetaRuleDto {
                state: self.edit_rule_state(),
                condition: MetaRuleEdit::NEVER,
                ..MetaRuleDto::default()
            });
            self.edit_changed = true;
        }
        y + ui.px(20.0) + ui.px(4.0)
    }

    /// The edited rule's state, while the rule is out being drawn.
    fn edit_rule_state(&self) -> String {
        self.drawing_state.clone()
    }

    /// \[Revert\] at the left once something changed, Delete on its own at the right.
    #[allow(clippy::too_many_lines)]
    fn editor_footer(&mut self, ui: &mut Ui<'_, '_, '_>, x: f32, y: f32, w: f32, h: f32) {
        let pal = Pal::of(&ui.t);
        let can_revert = self
            .edit_original
            .as_ref()
            .is_some_and(|o| !MetaRuleEdit::same_content(&self.edit_rule, o));
        let problem = self.save_problem();
        let draft = self.edit_index.is_none();
        let revert_w = self.btn_w(ui, Some(Glyph::Undo), "Revert", 60.0);
        let mut problem_x = x;
        if can_revert {
            problem_x += revert_w + ui.px(6.0);
        }
        if !problem.is_empty() && !self.edit_confirm_delete {
            let del = if draft { "Discard" } else { "Delete rule" };
            let room =
                (x + w - self.btn_w(ui, Some(Glyph::Trash), del, 70.0) - ui.px(6.0) - problem_x)
                    .max(ui.px(20.0));
            let style = ui.style(Face::Narrow9, pal.danger, 0.0);
            let shown = fit(ui, &style, &problem, room);
            ui.text(style, problem_x, y, h, &shown);
            tip_on(ui, Rect::new(problem_x, y, room, h), &problem);
        }
        if can_revert {
            let rr = Rect::new(x, y, revert_w, h);
            if self.button(
                ui,
                "revert rule",
                rr,
                Some(Glyph::Undo),
                "Revert",
                Look::Plain,
            ) {
                if let Some(o) = self.edit_original.clone() {
                    self.edit_rule = o;
                    self.focus = 0;
                    self.edit_changed = true;
                }
            }
            tip_on(
                ui,
                rr,
                "Undo every change since you opened this rule and save it that way",
            );
        } else if problem.is_empty() {
            let style = ui.style(Face::Narrow9, pal.faint, 0.0);
            let words = if draft {
                if self.rule_only {
                    "Added once it is filled in, or on Close."
                } else {
                    "Added once it is filled in, or on Back."
                }
            } else {
                "Changes save on their own."
            };
            ui.text(style, x, y, h, words);
        }
        if self.edit_confirm_delete {
            let kw = self.btn_w(ui, None, "Keep", 50.0);
            let yw = self.btn_w(ui, None, "Delete", 56.0);
            let style = ui.style(Face::Narrow10, pal.danger, 0.0);
            let qw = ui.measure(&style, "Delete this rule?");
            ui.text(
                style,
                x + w - kw - yw - ui.px(8.0) - qw - ui.px(6.0),
                y,
                h,
                "Delete this rule?",
            );
            if self.button(
                ui,
                "delete rule yes",
                Rect::new(x + w - kw - yw - ui.px(4.0), y, yw, h),
                None,
                "Delete",
                Look::Danger,
            ) {
                self.delete_edited_rule();
                return;
            }
            if self.button(
                ui,
                "delete rule keep",
                Rect::new(x + w - kw, y, kw, h),
                None,
                "Keep",
                Look::Plain,
            ) {
                self.edit_confirm_delete = false;
            }
        } else {
            let label = if draft { "Discard" } else { "Delete rule" };
            let dw = self.btn_w(ui, Some(Glyph::Trash), label, 70.0);
            let dr = Rect::new(x + w - dw, y, dw, h);
            if self.button(
                ui,
                "delete rule",
                dr,
                Some(Glyph::Trash),
                label,
                Look::Danger,
            ) {
                if draft {
                    self.autosave.clear();
                    self.leave_editor();
                } else {
                    self.edit_confirm_delete = true;
                }
            }
            tip_on(
                ui,
                dr,
                if draft {
                    "Drop this new rule. It was never added."
                } else {
                    "Delete this rule after asking"
                },
            );
        }
    }

    // =====================================================================
    //  State pickers and new states
    // =====================================================================

    /// A state picker ending with "+ New state...". The state picked, or a new state's name once
    /// its box is confirmed (true).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn state_picker(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        shown: &str,
        items: &[String],
        selected: Option<usize>,
        r: Rect,
        badge: Option<&str>,
    ) -> Option<(String, bool)> {
        if self.naming.as_deref() == Some(name) {
            return self.naming_box(ui, name, r).map(|n| (n, true));
        }
        let picked = self.picker(
            ui,
            name,
            shown,
            items,
            selected,
            r,
            Some(NEW_STATE_ENTRY),
            badge,
        )?;
        if picked == items.len() {
            self.naming = Some(name.to_owned());
            self.name_buf.clear();
            self.name_focus = true;
            self.name_problem = None;
            return None;
        }
        items.get(picked).map(|s| (s.clone(), false))
    }

    /// The name box a state picker turns into: \[name\]\[OK\]\[Cancel\], Enter for OK and Escape to
    /// cancel.
    fn naming_box(&mut self, ui: &mut Ui<'_, '_, '_>, name: &str, r: Rect) -> Option<String> {
        let pal = Pal::of(&ui.t);
        let bw = r.h + ui.px(4.0);
        let box_w = (r.w - 2.0 * (bw + ui.px(3.0))).max(ui.px(30.0));
        let box_name = format!("{name} new state");
        let id = box_id(&box_name);
        if self.name_focus {
            self.focus = id;
            self.name_focus = false;
        }
        let esc = self.focus == id
            && ui
                .ctx
                .input
                .keys
                .contains(&pyreal_ui_kit::input::vk::ESCAPE);
        let mut typed = std::mem::take(&mut self.name_buf);
        let br = Rect::new(r.x, r.y, box_w, r.h);
        let b = self.text_box(
            ui,
            &box_name,
            br,
            &mut typed,
            BoxLook {
                hint: "New state name...",
                ..BoxLook::default()
            },
        );
        self.typing_now |= b.active;
        let (state, problem) = MetaStateName::problem(&typed, &self.state_picks);
        self.name_buf = typed;
        if problem.is_some() && !state.is_empty() {
            flat::edge(ui, br, 3.0, pal.danger);
        }
        let ok_r = Rect::new(r.x + box_w + ui.px(3.0), r.y, bw, r.h);
        let ok = self.icon_button(
            ui,
            &format!("{name} ok"),
            ok_r,
            Glyph::Check,
            10.0,
            off_unless(Look::Lit, problem.is_none()),
        );
        let ok_tip = problem
            .clone()
            .unwrap_or_else(|| format!("Make the state '{state}' with Enter"));
        tip_on(ui, ok_r, &ok_tip);
        let cr = Rect::new(r.x + box_w + bw + ui.px(6.0), r.y, bw, r.h);
        let cancel = self.icon_button(
            ui,
            &format!("{name} cancel"),
            cr,
            Glyph::X,
            10.0,
            Look::Plain,
        );
        tip_on(ui, cr, "Cancel with Esc");
        self.name_problem.clone_from(&problem);
        if (b.entered || ok) && problem.is_none() {
            self.cancel_naming();
            self.focus = 0;
            self.add_local_state(&state);
            return Some(state);
        }
        if b.entered {
            // A bad name: keep typing, the reason shows under it.
            self.name_focus = true;
        }
        if cancel || esc {
            self.cancel_naming();
            self.focus = 0;
        }
        None
    }

    /// The name box's problem under the picker `name`. Its height, 0 when there is none.
    pub(super) fn problem_line(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        name: &str,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        if self.naming.as_deref() != Some(name) || self.name_buf.trim().is_empty() {
            return 0.0;
        }
        let Some(problem) = self.name_problem.clone() else {
            return 0.0;
        };
        let pal = Pal::of(&ui.t);
        let style = ui.style(Face::Narrow9, pal.danger, 0.0);
        let lh = ui.p.line_height(&style);
        let shown = fit(ui, &style, &problem, w - ui.px(4.0));
        ui.text(style, x + ui.px(2.0), y + ui.px(1.0), lh, &shown);
        lh + ui.px(3.0)
    }

    pub(super) fn cancel_naming(&mut self) {
        self.naming = None;
        self.name_problem = None;
    }

    /// Offers `name` in every state picker until the host lists it.
    fn add_local_state(&mut self, name: &str) {
        if !self.local_states.iter().any(|s| same(s, name)) {
            self.local_states.push(name.to_owned());
        }
        if index_of(&self.state_picks, name).is_none() {
            self.state_picks.push(name.to_owned());
        }
        if index_of(&self.states_only, name).is_none() {
            self.states_only.push(name.to_owned());
        }
    }

    /// Makes state `name` with its first rule, an empty Never to None that never fires, added at
    /// once: a state lives while a rule uses it. `open_it` opens that rule in the editor.
    pub(super) fn create_state(&mut self, name: &str, open_it: bool) {
        self.add_local_state(name);
        let first = MetaRuleEdit::placeholder(name);
        let index = self.data.rules.len();
        self.send_edit(MetaCmd::AddRule(first.clone()));
        self.data.rules.push(first.clone());
        self.rebuild_caches();
        if open_it {
            self.open_editor(Some(index), first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_met_is_edited_as_the_af_beside_it() {
        assert_eq!(edit_file_of("C:\\M\\hunt.met"), "C:\\M\\hunt.af");
        assert_eq!(edit_file_of("C:\\M\\hunt.af"), "C:\\M\\hunt.af");
        assert_eq!(edit_file_of(""), "");
    }

    #[test]
    fn a_not_keeps_one_part_and_a_plain_condition_none() {
        let mut c = MetaRuleDto {
            condition: MetaRuleEdit::ALL,
            children: vec![MetaRuleDto::default(), MetaRuleDto::default()],
            ..MetaRuleDto::default()
        };
        set_condition(&mut c, MetaRuleEdit::NOT);
        assert_eq!(c.children.len(), 1);
        set_condition(&mut c, 1);
        assert!(c.children.is_empty());
    }
}
