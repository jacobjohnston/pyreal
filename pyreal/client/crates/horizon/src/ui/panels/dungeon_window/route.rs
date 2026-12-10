//! The Dungeon Map's route bar: which route is open, New, Save, Save As, Undo and the way to the
//! Navigation window. Nothing unsaved is dropped and no other route is written over without a
//! yes.

use pyreal_rynthai_panel::flat::{self, Entry, Look};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::ui::{Face, Ui};

use super::{would_replace, Asks, Confirm, CONTROL, GAP, NAME_FIELD};
use crate::draw::Rect;
use crate::ui::paint::Align;
use crate::ui::panels::navigation::{NavRequest, NavView};
use crate::ui::panels::Windows;

/// The lines the list of routes shows before it scrolls.
const LIST_ROWS: usize = 10;

impl Windows {
    /// The row at the top: the route, or the name being typed, or the question being asked.
    pub(super) fn dungeon_route_bar(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        view: &NavView,
        inner: Rect,
        y: &mut f32,
        asks: &mut Asks,
    ) {
        let h = ui.px(CONTROL);
        let gap = ui.px(GAP);
        let row = Rect::new(inner.x, *y, inner.w, h);
        *y = row.bottom() + gap;
        if self.dungeon_window.confirm.is_some() {
            self.dungeon_question(ui, view, row, asks);
            return;
        }
        if self.dungeon_window.naming.is_some() {
            self.dungeon_naming(ui, view, row, asks);
            return;
        }
        let ready = view.in_world;
        let not_ready = "No character in the world.";
        let usable = |on: bool, why: &'static str| if on { Look::Plain } else { Look::Off(why) };
        let name = if view.dirty {
            format!("{} (unsaved)", view.name)
        } else {
            view.name.clone()
        };
        let list = Rect::new(row.x, row.y, ui.px(180.0), h);
        self.dungeon_window.routes_anchor = list;
        self.dungeon_window.texts.push(name.clone());
        let look = if self.dungeon_window.routes_open {
            Look::Lit
        } else {
            usable(ready, not_ready)
        };
        if flat::dropdown(ui, "route", list, &name, look) {
            let w = &mut self.dungeon_window;
            w.routes_open = !w.routes_open;
            w.routes_scroll = 0.0;
            w.routes_rect = None;
        }
        let mut x = list.right() + gap;
        let mut cell = |ui: &Ui<'_, '_, '_>, label: &str| {
            let w = Self::dungeon_key_w(ui, label);
            let r = Rect::new(x, row.y, w, h);
            x = r.right() + gap;
            r
        };
        let r = cell(ui, "New");
        if Self::dungeon_key(ui, "new", r, "New", usable(ready, not_ready), "") {
            if view.dirty {
                self.dungeon_window.confirm = Some(Confirm::Drop(None));
            } else {
                asks.push(NavRequest::New);
            }
        }
        let save = if view.file.is_none() {
            Look::Off("A new route has no file yet. Use Save As.")
        } else {
            usable(ready, not_ready)
        };
        let r = cell(ui, "Save");
        if Self::dungeon_key(ui, "save", r, "Save", save, "") {
            asks.push(NavRequest::Save);
        }
        let r = cell(ui, "Save As");
        if Self::dungeon_key(ui, "save as", r, "Save As", usable(ready, not_ready), "") {
            self.dungeon_window.naming = Some(String::new());
            self.typing_field = NAME_FIELD;
        }
        let r = Rect::new(x, row.y, ui.px(27.0), h);
        let undo = if view.can_undo {
            usable(ready, not_ready)
        } else {
            Look::Off("Nothing to take back.")
        };
        if flat::icon_key(
            ui,
            "undo",
            r,
            Glyph::Undo,
            undo,
            None,
            "Undo\nTake back the last step added, moved or deleted.",
        ) {
            asks.push(NavRequest::Undo);
        }
        let w = Self::dungeon_key_w(ui, "Navigation");
        let r = Rect::new(row.right() - w, row.y, w, h);
        if Self::dungeon_key(
            ui,
            "steps",
            r,
            "Navigation",
            Look::Plain,
            "The list of steps, and the steps made where you stand such as portals and recalls.",
        ) {
            self.dungeon_open_navigation(ui.time());
        }
    }

    /// The question asked before something is lost.
    fn dungeon_question(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        view: &NavView,
        row: Rect,
        asks: &mut Asks,
    ) {
        let Some(confirm) = self.dungeon_window.confirm.clone() else {
            return;
        };
        let (words, yes, hint) = match &confirm {
            Confirm::Drop(_) => (
                format!("Drop the unsaved changes to {}?", view.name),
                "Drop Them",
                "",
            ),
            Confirm::Replace(name) => (
                format!("Replace the route {}?", super::shown_name(name)),
                "Replace",
                "The route written over is kept in the Deleted folder.",
            ),
        };
        let gap = ui.px(GAP);
        let (yw, nw) = (
            Self::dungeon_key_w(ui, yes),
            Self::dungeon_key_w(ui, "Cancel"),
        );
        let no = Rect::new(row.right() - nw, row.y, nw, row.h);
        let a = Rect::new(no.x - gap - yw, row.y, yw, row.h);
        let text = Rect::new(row.x, row.y, a.x - gap - row.x, row.h);
        let t = ui.t;
        self.dungeon_line(ui, text, &words, t.text, Align::Left);
        if Self::dungeon_key(ui, "confirm yes", a, yes, Look::Danger, hint) {
            asks.push(match confirm {
                Confirm::Drop(Some(file)) => NavRequest::Open(file),
                Confirm::Drop(None) => NavRequest::New,
                Confirm::Replace(name) => NavRequest::SaveOver(name),
            });
            self.dungeon_window.confirm = None;
        }
        if Self::dungeon_key(ui, "confirm no", no, "Cancel", Look::Plain, "") {
            self.dungeon_window.confirm = None;
        }
    }

    /// The name typed for Save As.
    fn dungeon_naming(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        view: &NavView,
        row: Rect,
        asks: &mut Asks,
    ) {
        let gap = ui.px(GAP);
        let t = ui.t;
        let lw = flat::label(ui, row.x, row.y, row.h, "Save As", t.dim);
        let field = Rect::new(row.x + lw + gap, row.y, ui.px(220.0), row.h);
        let mut text = self.dungeon_window.naming.clone().unwrap_or_default();
        let entry = Entry {
            hint: "The route's name",
            ..Entry::words()
        };
        let entered = flat::entry(
            ui,
            "name",
            field,
            &mut text,
            &mut self.typing_field,
            NAME_FIELD,
            entry,
        );
        self.dungeon_window.naming = Some(text.clone());
        let named = super::route_file(&text).is_some();
        let (sw, cw) = (
            Self::dungeon_key_w(ui, "Save"),
            Self::dungeon_key_w(ui, "Cancel"),
        );
        let ok = Rect::new(field.right() + gap, row.y, sw, row.h);
        let cancel = Rect::new(ok.right() + gap, row.y, cw, row.h);
        let look = if named {
            Look::Plain
        } else {
            Look::Off("Type a name first.")
        };
        let pressed = Self::dungeon_key(ui, "name ok", ok, "Save", look, "");
        if (pressed || entered) && named {
            match would_replace(view, &text) {
                Some(other) => self.dungeon_window.confirm = Some(Confirm::Replace(other)),
                None => asks.push(NavRequest::SaveAs(text.trim().to_owned())),
            }
            self.dungeon_window.naming = None;
            self.typing_field = 0;
        }
        if Self::dungeon_key(ui, "name cancel", cancel, "Cancel", Look::Plain, "") {
            self.dungeon_window.naming = None;
            self.typing_field = 0;
        }
    }

    /// The open list of routes, over everything else in the window.
    pub(super) fn dungeon_route_list(
        &mut self,
        ui: &mut Ui<'_, '_, '_>,
        view: &NavView,
        body: Rect,
        asks: &mut Asks,
    ) {
        if !self.dungeon_window.routes_open {
            self.dungeon_window.routes_rect = None;
            return;
        }
        let anchor = self.dungeon_window.routes_anchor;
        let line = ui.px(flat::MENU_ROW);
        let pad = ui.px(4.0);
        let n = view.routes.len();
        let scrolls = n > LIST_ROWS;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a list's lines.
        let (shown, all) = (n.clamp(1, LIST_ROWS) as f32, n as f32);
        let h = shown * line + 2.0 * pad;
        let w = anchor.w.max(ui.px(200.0));
        let under = anchor.bottom() + ui.px(2.0);
        let y = if under + h <= body.bottom() {
            under
        } else {
            (anchor.y - h - ui.px(2.0)).max(body.y)
        };
        let r = Rect::new(anchor.x.round(), y.round(), w.round(), h.round());
        self.dungeon_window.routes_rect = Some(r);
        ui.ctx.over_quiet(&r);
        ui.ctx.input.popup(r);
        flat::popup(ui, r);
        let area = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, h - 2.0 * pad);
        let (first, narrow) = if scrolls {
            let mut offset = self.dungeon_window.routes_scroll;
            let room = flat::scroll(ui, "routes scroll", area, all * line, &mut offset);
            self.dungeon_window.routes_scroll = offset;
            let first = usize::try_from(pyreal_primitives::num::to_i32((offset / line).round()))
                .unwrap_or(0);
            (first, room)
        } else {
            (0, 0.0)
        };
        if view.routes.is_empty() {
            let t = ui.t;
            let style = ui.style(Face::Narrow11, t.dim, 0.0);
            ui.text(style, area.x + ui.px(6.0), area.y, line, "No routes yet");
        }
        let current = view
            .file
            .as_ref()
            .and_then(|f| view.routes.iter().position(|r| r.eq_ignore_ascii_case(f)));
        let mut chosen = None;
        for (i, file) in view.routes.iter().enumerate().skip(first).take(LIST_ROWS) {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: ten lines.
            let ir = Rect::new(
                area.x,
                area.y + line * (i - first) as f32,
                area.w - narrow,
                line,
            );
            let label = super::shown_name(file);
            if flat::menu_row(
                ui,
                &format!("item {label}"),
                ir,
                label,
                current == Some(i),
                Look::Plain,
            ) {
                chosen = Some(i);
            }
        }
        ui.flush_text();
        let Some(i) = chosen else { return };
        self.dungeon_window.routes_open = false;
        self.dungeon_window.routes_rect = None;
        let Some(file) = view.routes.get(i) else {
            return;
        };
        if view.dirty {
            self.dungeon_window.confirm = Some(super::Confirm::Drop(Some(file.clone())));
        } else {
            asks.push(NavRequest::Open(file.clone()));
        }
    }
}
