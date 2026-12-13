//! The Hotkeys tab's row, ported from RynthCore's `HotkeysSettingsUi`: the Hotkeys On switch, the
//! list of hotkeys (each with its key, what it does, an on and off box, and keys to move it up or
//! down, edit it and remove it), Add hotkey, and the editor under the list. The editor's Key is
//! captured (the next key pressed with its modifiers, which the game never gets, Esc cancelling),
//! its Action is picked from the built-ins Pyreal can do or is a chat command, and Set the meta
//! state asks for the state. Keys bound twice and keys Pyreal's own key bindings use are warned
//! about, never refused.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::Face;

use super::draw::Pen;
use crate::draw::Rect;
use crate::ui::hotkeys::{self, Editor, HotkeyBinding, COMMAND, META_STATE_ID, VTANK_GROUP};

/// The list's item for a chat command.
const CHAT_COMMAND_ITEM: &str = "Chat command...";

/// What the tab says under the switch.
const NOTE: &str = "A hotkey works in the world while you aren't typing in a text box. F keys, Pause and Scroll Lock work while you type too. The key goes to the hotkey and the game doesn't get it. Hotkeys are kept for this PC, so every character on it has the same ones. /rc hotkey does the same from the chat.";

/// Sizes in RynthAi pixels.
const CHECK_H: f32 = 24.0;
const ROW_H: f32 = 36.0;
const ICON: f32 = 20.0;
const LABEL_W: f32 = 76.0;
const ITEM_H: f32 = 22.0;
const LINE_H: f32 = 14.0;

impl Pen<'_, '_, '_, '_> {
    /// The Hotkeys tab's row `id`, drawn across `r` from `*y`, which it moves on past what it
    /// drew. Its Hotkeys On switch is the control named by the row.
    pub(super) fn hotkeys(&mut self, id: &str, r: Rect, y: &mut f32) {
        let mut editor = self.hk.editor.clone();
        if let Some(e) = editor.as_mut().filter(|e| e.waiting) {
            if let Some(taken) = self.hk.take_capture() {
                e.waiting = false;
                if let Some(c) = taken {
                    e.combo = c;
                }
            }
        }
        let t = self.ui.t;
        // The master switch.
        let label = "Hotkeys On";
        let style = self.ui.style(Face::Narrow11, t.text, 0.0);
        let w = self.u(28.0) + self.ui.measure(&style, label);
        let at = Rect::new(r.x, *y, w, self.u(CHECK_H));
        let on = self.hk.enabled();
        if let Some(v) = flat::check(&mut self.ui, id, at, label, on, Look::Plain) {
            self.hk.set_enabled(v);
        }
        self.s.texts.push(label.to_owned());
        if self.ui.ctx.over_quiet(&at) {
            self.ui.tip(
                label,
                &["When it is off no hotkey fires, and they are all kept. /rc hotkey on and /rc hotkey off switch it too."],
            );
        }
        *y += self.u(CHECK_H);
        self.lines(r, y, NOTE, t.faint);
        if self.hk.write_failed {
            self.warning(
                r,
                y,
                "Pyreal could not write the hotkeys file, so a change may not be kept.",
            );
        }
        // The list.
        *y += self.u(8.0);
        *y = flat::section(&mut self.ui, r.x, *y, r.w, "Your Hotkeys") + self.u(2.0);
        self.s.texts.push("Your Hotkeys".to_owned());
        let list: Vec<HotkeyBinding> = self.hk.bindings().to_vec();
        if list.is_empty() {
            self.lines(
                r,
                y,
                "No hotkeys yet. Add hotkey picks a key and what it does.",
                t.faint,
            );
        }
        let shadowed = hotkeys::shadowed(&list);
        for (i, b) in list.iter().enumerate() {
            self.binding_row(r, y, &list, i, b, shadowed.contains(&i), &mut editor);
        }
        *y += self.u(4.0);
        match editor.as_mut() {
            None => {
                let caption = "Add hotkey";
                let style = self.ui.style(Face::NarrowBold11, t.text, 0.16);
                let w = self.ui.measure(&style, &caption.to_uppercase()) + self.u(24.0);
                let at = Rect::new(r.x, *y, w.max(self.u(110.0)), self.u(flat::CONTROL_H));
                if flat::key_tip(
                    &mut self.ui,
                    "add hotkey",
                    at,
                    caption,
                    Look::Plain,
                    "Add hotkey\nBinds a key to a built-in action or a chat command.",
                ) {
                    let e = Editor::open(None, None);
                    self.hk.cancel_capture();
                    self.hk.begin_capture();
                    editor = Some(e);
                }
                *y += at.h + self.u(4.0);
            }
            Some(e) => {
                if self.editor(r, y, &list, e) {
                    if e.waiting {
                        self.hk.cancel_capture();
                    }
                    editor = None;
                }
            }
        }
        self.hk.editor = editor;
    }

    /// Lines of small words across `r` from `*y`, wrapped.
    fn lines(&mut self, r: Rect, y: &mut f32, text: &str, colour: u32) {
        let style = self.ui.style(Face::Narrow10, colour, 0.0);
        let lines = self.ui.p.wrap(&style, text, r.w);
        let h = self.u(LINE_H);
        *y += self.u(2.0);
        for line in &lines {
            self.ui.text(style, r.x, *y, h, line);
            *y += h;
        }
        *y += self.u(2.0);
        self.s.texts.push(text.to_owned());
    }

    /// A warning across `r` from `*y`: the warning glyph and its words.
    fn warning(&mut self, r: Rect, y: &mut f32, text: &str) {
        let t = self.ui.t;
        let side = self.u(LINE_H);
        let at = Rect::new(r.x, *y + self.u(2.0), side, side);
        flat::icon(&mut self.ui, Glyph::Warning, at, 10.0, t.hi);
        let inner = Rect::new(r.x + side + self.u(4.0), r.y, r.w - side - self.u(4.0), r.h);
        self.lines(inner, y, text, t.hi);
    }

    /// One hotkey of the list: its on and off box, its key, what it does, its keys at the right,
    /// and under it what is wrong with it.
    #[allow(clippy::too_many_arguments)]
    fn binding_row(
        &mut self,
        r: Rect,
        y: &mut f32,
        list: &[HotkeyBinding],
        i: usize,
        b: &HotkeyBinding,
        shadowed: bool,
        editor: &mut Option<Editor>,
    ) {
        let t = self.ui.t;
        let row = Rect::new(r.x, *y, r.w, self.u(ROW_H));
        if editor.as_ref().is_some_and(|e| e.index == Some(i)) {
            let mark = RowMark {
                selected: true,
                active: false,
            };
            flat::table_row(&mut self.ui, row, 0, mark);
        }
        let x = r.x + self.u(4.0);
        let box_w = self.u(20.0);
        let check = Rect::new(x, row.y + self.u(2.0), box_w, self.u(18.0));
        let name = format!("hotkey {i} on");
        if let Some(v) = flat::check(&mut self.ui, &name, check, "", b.enabled, Look::Plain) {
            let mut nb = b.clone();
            nb.enabled = v;
            self.hk.replace(i, nb);
        }
        if self.ui.ctx.over_quiet(&check) {
            let says = if b.enabled {
                "On. Click to switch this hotkey off."
            } else {
                "Off. Click to switch this hotkey on."
            };
            self.ui.tip(&b.combo.to_string(), &[says]);
        }
        let icons_w = 4.0 * self.u(ICON) + 3.0 * self.u(2.0);
        let text_x = check.right() + self.u(6.0);
        let text_w = (row.right() - icons_w - self.u(8.0) - text_x).max(self.u(40.0));
        let combo = b.combo.to_string();
        let lit = b.enabled && b.available();
        let style = self.ui.style(
            Face::NarrowBold11,
            if lit { t.accent } else { t.faint },
            0.0,
        );
        self.ui
            .text(style, text_x, row.y + self.u(1.0), self.u(16.0), &combo);
        self.s.texts.push(combo.clone());
        let what = hotkeys::describe(b);
        let at = Rect::new(text_x, row.y + self.u(17.0), text_w, self.u(LINE_H));
        self.words(
            at,
            Face::Narrow10,
            if lit { t.text } else { t.faint },
            &what,
        );
        self.s.texts.push(what.clone());
        let text_rect = Rect::new(text_x, row.y, text_w, row.h);
        if self.ui.ctx.over_quiet(&text_rect) {
            let off = if b.enabled { "" } else { " It is off." };
            let says = format!("{combo} runs {what}.{off}");
            self.ui.tip(&combo, &[&says]);
        }
        // Up, down, edit and remove.
        let mut kx = row.right() - icons_w;
        let ky = row.y + self.u(2.0);
        let side = self.u(ICON);
        let keys: [(&str, Glyph, bool, &str); 4] = [
            (
                "up",
                Glyph::CaretUp,
                i > 0,
                "Move up\nOf two hotkeys on the same key, the higher one fires.",
            ),
            ("down", Glyph::CaretDown, i + 1 < list.len(), "Move down"),
            (
                "edit",
                Glyph::Sliders,
                true,
                "Edit\nChanges the key or what it does.",
            ),
            ("remove", Glyph::Trash, true, "Remove\nRemoves this hotkey."),
        ];
        for (word, glyph, usable, tip) in keys {
            let at = Rect::new(kx, ky, side, side);
            let look = if usable { Look::Plain } else { Look::Off("") };
            let name = format!("hotkey {i} {word}");
            if flat::icon_key(&mut self.ui, &name, at, glyph, look, None, tip) && usable {
                match word {
                    "up" => {
                        self.hk.move_by(i, -1);
                    }
                    "down" => {
                        self.hk.move_by(i, 1);
                    }
                    "edit" => {
                        self.hk.cancel_capture();
                        *editor = Some(Editor::open(Some(i), Some(b)));
                    }
                    _ => {
                        self.hk.remove_at(i);
                        match editor.as_mut().and_then(|e| e.index.map(|x| (e, x))) {
                            Some((_, x)) if x == i => {
                                self.hk.cancel_capture();
                                *editor = None;
                            }
                            Some((e, x)) if x > i => e.index = Some(x - 1),
                            _ => {}
                        }
                    }
                }
            }
            kx += side + self.u(2.0);
        }
        *y += row.h;
        let action = hotkeys::find(&b.action);
        let warn = if !b.is_command() && action.is_none() {
            Some(format!(
                "Pyreal doesn't know the action '{}'. It is kept and never fires.",
                b.action
            ))
        } else if let Some(why) = action.and_then(|a| a.does.err()) {
            Some(format!(
                "Pyreal can't do this, so it is kept and never fires. {why}"
            ))
        } else if shadowed && b.enabled {
            Some(format!(
                "Never fires, as a hotkey higher in the list has {combo}."
            ))
        } else if b.is_command() && b.command.trim().is_empty() {
            Some("No chat command yet. Edit it to add one.".to_owned())
        } else if action.is_some_and(|a| a.has_param()) && b.command.trim().is_empty() {
            Some("No state picked yet. Edit it to pick one.".to_owned())
        } else {
            None
        };
        if let Some(w) = warn {
            let inner = Rect::new(text_x, r.y, r.right() - text_x, r.h);
            self.warning(inner, y, &w);
        }
        *y += self.u(2.0);
    }

    /// A label at the left of an editor's line from `*y`.
    fn editor_label(&mut self, r: Rect, y: f32, text: &str, tip: &str) {
        let t = self.ui.t;
        let at = Rect::new(r.x, y, self.u(LABEL_W), self.u(flat::CONTROL_H));
        self.words(at, Face::Narrow11, t.text, text);
        self.s.texts.push(text.to_owned());
        if self.ui.ctx.over_quiet(&at) {
            self.ui.tip(text, &[tip]);
        }
    }

    /// The editor under the list for `e`. True once it is closed, saved or not.
    #[allow(clippy::too_many_lines)]
    fn editor(&mut self, r: Rect, y: &mut f32, list: &[HotkeyBinding], e: &mut Editor) -> bool {
        let t = self.ui.t;
        let title = if e.index.is_none() {
            "New Hotkey"
        } else {
            "Edit Hotkey"
        };
        *y += self.u(6.0);
        *y = flat::section(&mut self.ui, r.x, *y, r.w, title) + self.u(4.0);
        self.s.texts.push(title.to_owned());
        let ch = self.u(flat::CONTROL_H);
        let line = self.u(flat::CONTROL_H + 6.0);
        let cx = r.x + self.u(LABEL_W);
        let cw = (r.right() - cx).max(self.u(80.0));
        // The key: click, then press it.
        self.editor_label(
            r,
            *y,
            "Key",
            "Click, then press the key with any of Ctrl, Alt and Shift. Esc cancels.",
        );
        let key_rect = Rect::new(cx, *y, cw, ch);
        let shown = if e.waiting {
            "Press a key... (Esc cancels)".to_owned()
        } else if e.combo.is_empty() {
            "Click to set".to_owned()
        } else {
            e.combo.to_string()
        };
        let hit = self.ui.hit("hotkey key", key_rect, true);
        flat::field(
            &mut self.ui,
            key_rect,
            &shown,
            false,
            false,
            true,
            e.waiting,
        );
        self.s.texts.push(shown.clone());
        if hit.over {
            let says = if e.waiting {
                "Waiting for a key. Click again or press Esc to stop."
            } else {
                "Click, then press the key with its modifiers."
            };
            self.ui.tip("Key", &[says]);
        }
        if hit.click {
            if e.waiting {
                self.hk.cancel_capture();
                e.waiting = false;
            } else {
                self.hk.begin_capture();
                e.waiting = true;
            }
        }
        *y += line;
        if e.waiting && !self.hk.capture_note().is_empty() {
            let note = self.hk.capture_note().to_owned();
            self.warning(Rect::new(cx, r.y, cw, r.h), y, &note);
        }
        // The action: a built-in, or a chat command.
        self.editor_label(
            r,
            *y,
            "Action",
            "What the key does. It runs a built-in action or any chat command, such as /ra start.",
        );
        let picked = if e.is_command() {
            None
        } else {
            hotkeys::find(&e.action)
        };
        let current = if e.is_command() {
            CHAT_COMMAND_ITEM.to_owned()
        } else {
            match picked {
                None => e.action.clone(),
                Some(a) if a.group.is_empty() => a.name.to_owned(),
                Some(a) => format!("{}  ({})", a.name, a.group),
            }
        };
        let drop = Rect::new(cx, *y, cw, ch);
        let look = if e.picking { Look::Lit } else { Look::Plain };
        if flat::dropdown(&mut self.ui, "hotkey action", drop, &current, look) {
            e.picking = !e.picking;
        }
        self.s.texts.push(current.clone());
        if let Some(a) = picked.filter(|a| !a.tip.is_empty()) {
            if self.ui.ctx.over_quiet(&drop) {
                self.ui.tip(a.name, &[a.tip]);
            }
        }
        *y += line;
        if e.picking {
            self.action_list(Rect::new(cx, r.y, cw, r.h), y, e);
        }
        if let Some(why) = picked.and_then(|a| a.does.err()) {
            let says = format!("Pyreal can't do this action. {why}");
            self.warning(Rect::new(cx, r.y, cw, r.h), y, &says);
        }
        let picked = if e.is_command() {
            None
        } else {
            hotkeys::find(&e.action)
        };
        // The meta state, for Set the meta state.
        if let Some(a) = picked.filter(|a| a.has_param()) {
            let label = a.param.unwrap_or_default();
            let meta = a.id.eq_ignore_ascii_case(META_STATE_ID);
            self.editor_label(
                r,
                *y,
                label,
                "The meta state to switch to. Pick one of the loaded meta's states, or type a name.",
            );
            let states = self.data.meta_states.clone();
            let list_w = if meta && !states.is_empty() {
                ch + self.u(4.0)
            } else {
                0.0
            };
            let b = Rect::new(cx, *y, cw - list_w, ch);
            if let Some(text) = self.typed("hotkey state", b, &e.param, false, "") {
                e.param = text.trim().to_owned();
            }
            if e.param.is_empty() && !self.s.typing.iter().any(|t| t.key == "hotkey state") {
                let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                self.words(inner, Face::Narrow11, t.faint, "state name");
            }
            if list_w > 0.0 {
                let k = Rect::new(b.right() + self.u(4.0), *y, ch, ch);
                if flat::icon_key(
                    &mut self.ui,
                    "hotkey states",
                    k,
                    Glyph::CaretDown,
                    if e.picking_state {
                        Look::Lit
                    } else {
                        Look::Plain
                    },
                    None,
                    "The loaded meta's states",
                ) {
                    e.picking_state = !e.picking_state;
                }
            }
            *y += line;
            if e.picking_state && !states.is_empty() {
                let at = Rect::new(cx, r.y, cw, r.h);
                for s in &states {
                    let item = Rect::new(at.x, *y, at.w, self.u(ITEM_H));
                    let on = s.eq_ignore_ascii_case(e.param.trim());
                    if flat::menu_row(
                        &mut self.ui,
                        &format!("hotkey state {s}"),
                        item,
                        s,
                        on,
                        Look::Plain,
                    ) {
                        e.param.clone_from(s);
                        e.picking_state = false;
                    }
                    *y += item.h;
                }
                *y += self.u(4.0);
            }
            if meta && states.is_empty() {
                self.lines(
                    Rect::new(cx, r.y, cw, r.h),
                    y,
                    "No meta is loaded, so type the state's name.",
                    t.faint,
                );
            } else if meta
                && !e.param.trim().is_empty()
                && !states
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(e.param.trim()))
            {
                let says = format!(
                    "The loaded meta has no state '{}'. It may be in another meta.",
                    e.param.trim()
                );
                self.warning(Rect::new(cx, r.y, cw, r.h), y, &says);
            }
        }
        // The chat command.
        if e.is_command() {
            self.editor_label(
                r,
                *y,
                "Command",
                "The chat line to run, starting with /, such as /ra start or /vt opt set enablecombat true.",
            );
            let b = Rect::new(cx, *y, cw, ch);
            if let Some(text) = self.typed("hotkey command", b, &e.command, false, "") {
                e.command = text.trim().to_owned();
            }
            if e.command.is_empty() && !self.s.typing.iter().any(|t| t.key == "hotkey command") {
                let inner = Rect::new(b.x + self.u(6.0), b.y, b.w - self.u(12.0), b.h);
                self.words(inner, Face::Narrow11, t.faint, "/ra start");
            }
            *y += line;
            let cmd = e.command.trim();
            if !cmd.is_empty() && !cmd.starts_with('/') {
                self.warning(
                    Rect::new(cx, r.y, cw, r.h),
                    y,
                    "A chat command starts with /, as /ra start does.",
                );
            }
        }
        // What the key takes from elsewhere: allowed, and said.
        let game_keys = self.data.game_keys.clone();
        for w in hotkeys::warnings(list, e.combo, e.index, game_keys.as_deref()) {
            self.warning(r, y, &w);
        }
        // Save and Cancel.
        *y += self.u(4.0);
        let saving = e.binding();
        let save = Rect::new(r.x, *y, self.u(96.0), ch);
        let why = saving.as_ref().err().copied().unwrap_or("");
        let look = if saving.is_ok() {
            Look::Plain
        } else {
            Look::Off(why)
        };
        let mut closed = false;
        if flat::key(&mut self.ui, "hotkey save", save, "Save", look) {
            if let Ok(b) = saving.clone() {
                match e.index {
                    Some(i) if self.hk.replace(i, b.clone()) => {}
                    _ => self.hk.add(b),
                }
                closed = true;
            }
        }
        if saving.is_ok() && self.ui.ctx.over_quiet(&save) {
            self.ui.tip(
                "Save",
                &["Saves this hotkey. It works at once, for every character on this PC."],
            );
        }
        let cancel = Rect::new(save.right() + self.u(6.0), *y, self.u(96.0), ch);
        if flat::key_tip(
            &mut self.ui,
            "hotkey cancel",
            cancel,
            "Cancel",
            Look::Plain,
            "Cancel\nCloses the editor without saving.",
        ) {
            closed = true;
        }
        *y += ch + self.u(6.0);
        closed
    }

    /// The list of actions, open under the Action box: Chat command, the built-ins Pyreal can do,
    /// and the More bot actions under their own heading.
    fn action_list(&mut self, r: Rect, y: &mut f32, e: &mut Editor) {
        let t = self.ui.t;
        let item_h = self.u(ITEM_H);
        let pad = self.u(4.0);
        let offered: Vec<&hotkeys::HotkeyAction> =
            hotkeys::built_ins().filter(|a| a.offered()).collect();
        let heads = 1 + usize::from(offered.iter().any(|a| a.group == VTANK_GROUP));
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a list of a few dozen.
        let h = item_h * (offered.len() + 1 + heads) as f32 + 2.0 * pad;
        let area = Rect::new(r.x, *y, r.w, h);
        flat::popup(&mut self.ui, area);
        let mut at = *y + pad;
        let x = r.x + pad;
        let w = r.w - 2.0 * pad;
        let item = Rect::new(x, at, w, item_h);
        if flat::menu_row(
            &mut self.ui,
            "hotkey action command",
            item,
            CHAT_COMMAND_ITEM,
            e.is_command(),
            Look::Plain,
        ) {
            e.action = COMMAND.to_owned();
            e.picking = false;
        }
        if self.ui.ctx.over_quiet(&item) {
            self.ui.tip(
                CHAT_COMMAND_ITEM,
                &["Runs a chat command as if typed, such as /ra start or /vt setmetastate Hunting."],
            );
        }
        at += item_h;
        let mut group = "";
        for a in offered {
            if a.group != group {
                group = a.group;
                let style = self.ui.style(Face::NarrowBold11, t.hi, 0.0);
                self.ui.text(style, x + self.u(4.0), at, item_h, group);
                self.s.texts.push(group.to_owned());
                let head = Rect::new(x, at, w, item_h);
                if self.ui.ctx.over_quiet(&head) {
                    self.ui.tip(
                        group,
                        &["More of what the bot can do on a key, by the names VirindiTank's hotkeys use. Start and stop, Combat, Buffing, Navigation, Looting and Force rebuff are the built-ins above."],
                    );
                }
                at += item_h;
            }
            let indent = if a.group.is_empty() {
                0.0
            } else {
                self.u(10.0)
            };
            let item = Rect::new(x + indent, at, w - indent, item_h);
            let on = a.id.eq_ignore_ascii_case(&e.action);
            if flat::menu_row(
                &mut self.ui,
                &format!("hotkey action {}", a.id),
                item,
                a.name,
                on,
                Look::Plain,
            ) {
                e.action = a.id.to_owned();
                e.picking = false;
            }
            self.s.texts.push(a.name.to_owned());
            if !a.tip.is_empty() && self.ui.ctx.over_quiet(&item) {
                self.ui.tip(a.name, &[a.tip]);
            }
            at += item_h;
        }
        *y += h + self.u(4.0);
    }
}
