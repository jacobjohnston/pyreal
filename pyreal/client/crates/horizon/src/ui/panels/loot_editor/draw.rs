//! The Loot Editor's pages, bars and lists.

use pyreal_rynthai_panel::theme::Theme;

use super::model::{self, Kind, LootRule, ACTIONS, KEEP_UP_TO};
use super::pen::{Look, Pen, OVER_WASH, RED, SMALL, TEXT};
use super::{
    vocab, Confirm, Data, LootEditRequest, Naming, Page, Pop, Popup, Then, Verdict, FILTER_BOX,
    NAME_BOX, SEARCH_BOX,
};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;

/// `n` as a length on the screen.
#[allow(clippy::cast_precision_loss)]
fn f(n: usize) -> f32 {
    // LINT-OK: counts of rules, requirements and items on screen.
    n as f32
}

/// The first row `offset` scrolls to, rows `row` tall.
fn first_row(offset: f32, row: f32) -> usize {
    usize::try_from(pyreal_primitives::num::to_i32((offset / row).floor())).unwrap_or(0)
}

/// The action filter's choices: its label and the action, `None` for all.
const FILTERS: [(&str, Option<i64>); 6] = [
    ("All", None),
    ("Keep", Some(1)),
    ("Keep #", Some(KEEP_UP_TO)),
    ("Salvage", Some(2)),
    ("Sell", Some(3)),
    ("Read", Some(4)),
];

/// What Save says while there is nothing to save, and while nothing is open.
const NOTHING_TO_SAVE: &str = "Nothing has changed since it was saved.";
const NOTHING_OPEN: &str = "Open a profile first, or make one with File, New.";
const REORDER_FILTERED: &str = "Clear the search and the action filter to move rules.";

/// One line of a list.
struct Item {
    key: String,
    label: String,
    on: bool,
    /// Why it can't be chosen.
    not: Option<&'static str>,
}

impl Item {
    fn new(key: impl Into<String>, label: impl Into<String>, on: bool) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            on,
            not: None,
        }
    }
}

/// The pointer taken from what lies under a list, to be given back to it.
pub(super) struct Covered {
    pressed: [bool; 3],
    mouse: (f32, f32),
    wheel: f32,
}

/// A list's line height, and how many it shows before it scrolls.
const ITEM: f32 = 26.0;
const ITEMS: usize = 14;

impl Pen<'_, '_, '_> {
    // ---- The bars ----

    /// The file bar and the search bar: where the page starts.
    pub(super) fn toolbar(&mut self, body: Rect, data: &Data) -> f32 {
        let h = self.u(24.0);
        let gap = self.u(6.0);
        let x0 = body.x + self.u(8.0);
        let mut y = body.y + self.u(6.0);
        let in_use = |f: &str| {
            data.in_use
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case(f))
        };
        // The profile.
        let pr = Rect::new(x0, y, self.u(260.0), h);
        let (label, colour) = match &self.s.file {
            Some(f) if in_use(f) => (format!("{f}   (in use)"), self.t.accent),
            Some(f) => (f.clone(), self.t.accent),
            None if data.profiles.is_empty() => ("No profiles yet".to_owned(), self.t.dim),
            None => ("Choose a profile".to_owned(), self.t.dim),
        };
        if self.choice("profile", pr, &label, colour) {
            self.open_popup(Pop::Profiles, pr);
        }
        if self.ctx.over_quiet(&pr) {
            self.tip(
                "Loot profile",
                &["The profile being edited, from the Loot folder. The one Auto-Loot uses says (in use)."],
            );
        }
        let mut x = pr.right() + gap;
        // Save.
        let dirty = self.s.dirty();
        let look = if self.s.doc.is_none() {
            Look::Greyed(NOTHING_OPEN)
        } else if dirty {
            Look::Lit
        } else {
            Look::Greyed(NOTHING_TO_SAVE)
        };
        let (r, click) = self.button_at(
            "save",
            x,
            y,
            "Save",
            look,
            "Writes the profile to its file. The file it replaces is kept beside it as .bak.",
        );
        if click {
            self.save(false);
        }
        x = r.right() + gap;
        // The file menu.
        let fr = Rect::new(x, y, self.u(78.0), h);
        if self.choice("file menu", fr, "File", self.t.text) {
            self.open_popup(Pop::FileMenu, fr);
        }
        if self.ctx.over_quiet(&fr) {
            self.tip(
                "File",
                &["New, Save As, Rename, Move to Deleted and Reload."],
            );
        }
        x = fr.right() + gap;
        // Auto-Loot's profile.
        self.use_button(x, y, data);
        if dirty {
            let r = Rect::new(body.right() - self.u(130.0), y, self.u(122.0), h);
            self.text(r, SMALL, self.t.accent, Align::Right, "Unsaved changes");
        }
        y += h + self.u(8.0);
        // The search and the action filter.
        let sr = Rect::new(x0, y, self.u(250.0), h);
        self.note("search", sr);
        kit::text_box(
            self.p,
            self.ctx,
            sr,
            &mut self.s.search,
            &mut self.s.focus,
            SEARCH_BOX,
        );
        if self.s.search.is_empty() && self.s.focus != SEARCH_BOX {
            let inner = Rect::new(sr.x + self.u(8.0), sr.y, sr.w - self.u(12.0), sr.h);
            self.text(
                inner,
                SMALL,
                self.t.faint,
                Align::Left,
                "Search names and requirements",
            );
        }
        let mut x = sr.right() + gap;
        for (label, action) in FILTERS {
            let look = if self.s.filter == action {
                Look::Lit
            } else {
                Look::Plain
            };
            let (r, click) = self.button_at(
                &format!("filter {label}"),
                x,
                y,
                label,
                look,
                "Shows only the rules of this action.",
            );
            if click {
                self.s.filter = action;
                self.s.list_scroll = 0.0;
                if self.s.page != Page::Rules {
                    self.s.page = Page::Rules;
                }
            }
            x = r.right() + self.u(3.0);
        }
        // The pages.
        let mut px = body.right() - self.u(8.0);
        for (name, label, page, tip) in [
            (
                "page items",
                "Your Items",
                Page::Items,
                "Tries the profile as edited on the items you carry and in the open corpse or chest.",
            ),
            ("page rules", "Rules", Page::Rules, "The profile's rules, first to last."),
        ] {
            let w = self.measure(TEXT, label) + self.u(22.0);
            px -= w;
            let r = Rect::new(px, y, w, h);
            let on = self.s.page == page
                || (page == Page::Rules && matches!(self.s.page, Page::Rule(_)));
            if self.button(name, r, label, if on { Look::Lit } else { Look::Plain }) {
                self.s.page = page;
            }
            if self.ctx.over_quiet(&r) {
                self.tip(label, &[tip]);
            }
            px -= self.u(3.0);
        }
        y + h + self.u(8.0)
    }

    /// Use for Auto-Loot: the profile open becomes Auto-Loot's; pressed in while it is.
    fn use_button(&mut self, x: f32, y: f32, data: &Data) {
        let file = self.s.file.clone();
        let in_use = file.as_ref().is_some_and(|f| {
            data.in_use
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case(f))
        });
        let label = if in_use {
            "Auto-Loot uses it"
        } else {
            "Use for Auto-Loot"
        };
        if let Some(why) = &data.refused {
            let (r, _) = self.button_at(
                "use",
                x,
                y,
                label,
                Look::Greyed("This world's rules don't allow Auto-Loot."),
                "",
            );
            if self.ctx.over_quiet(&r) {
                self.tip = None;
                self.tip(label, &[why.as_str()]);
            }
            return;
        }
        let Some(file) = file else {
            let _ = self.button_at("use", x, y, label, Look::Greyed(NOTHING_OPEN), "");
            return;
        };
        let (look, tip) = if in_use {
            (
                Look::Lit,
                "Auto-Loot and Auto-Sell use this profile, as saved. Click to loot by your Keep \
                 marks only.",
            )
        } else {
            (
                Look::Plain,
                "Auto-Loot and Auto-Sell use this profile, as saved, from now on.",
            )
        };
        let (_, click) = self.button_at("use", x, y, label, look, tip);
        if click {
            if in_use {
                self.s.use_asked = Some(None);
                self.s.say("Auto-Loot now loots by your Keep marks only.");
            } else {
                self.s.say(format!("Auto-Loot uses {file} now."));
                self.s.use_asked = Some(Some(file));
            }
        }
    }

    /// The bar at the foot: a question, a name box, or the page's buttons and the last sentence.
    pub(super) fn footer(&mut self, bar: Rect, data: &Data) {
        let _ = data;
        let h = self.u(24.0);
        let y = bar.y + (bar.h - h) / 2.0;
        let x0 = bar.x + self.u(8.0);
        self.fill(Rect::new(bar.x, bar.y, bar.w, self.u(1.0)), self.t.line);
        if let Some(c) = self.s.confirm.clone() {
            self.question(&c, x0, y, bar);
            return;
        }
        if let Some(n) = self.s.naming {
            self.name_box(n, x0, y, bar);
            return;
        }
        let mut x = x0;
        if self.s.doc.is_some() && self.s.page == Page::Rules {
            let (r, click) = self.button_at(
                "add rule",
                x,
                y,
                "+ Add rule",
                Look::Plain,
                "Adds a rule at the end and opens it.",
            );
            if click {
                self.add_rule(None);
            }
            x = r.right() + self.u(6.0);
            let (r, click) = self.button_at(
                "insert rule",
                x,
                y,
                "+ Insert rule",
                Look::Plain,
                "Adds a rule before the one last chosen (else first) and opens it.",
            );
            if click {
                let at = self.s.selected.unwrap_or(0);
                self.add_rule(Some(at));
            }
            x = r.right() + self.u(10.0);
        }
        let colour = if self.s.said_bad { RED } else { self.t.dim };
        let said = self.s.said.clone();
        self.text(
            Rect::new(x, y, bar.right() - x - self.u(8.0), h),
            SMALL,
            colour,
            Align::Left,
            &said,
        );
    }

    fn question(&mut self, c: &Confirm, x0: f32, y: f32, bar: Rect) {
        let file = self.s.file.clone().unwrap_or_default();
        let (words, yes, no_reload) = match c {
            Confirm::Discard(then) => (
                match then {
                    Then::Open(n) => format!("Drop your unsaved changes and open {n}?"),
                    Then::Reload => format!("Drop your unsaved changes and read {file} again?"),
                    Then::Name(_) => "Drop your unsaved changes?".to_owned(),
                },
                "Drop changes",
                false,
            ),
            Confirm::Conflict => (
                format!("{file} changed on disk since you opened it."),
                "Save anyway",
                true,
            ),
            Confirm::Replace(n) => (
                format!(
                    "{} is already there. Replace it? The old one goes to Deleted.",
                    n.trim()
                ),
                "Replace",
                false,
            ),
            Confirm::Delete => (
                format!("Move {file} to the Deleted folder? If Auto-Loot uses it, it stops."),
                "Move to Deleted",
                false,
            ),
        };
        let mut x = bar.right() - self.u(8.0);
        let mut buttons = vec![("confirm no", "Cancel", Look::Plain)];
        if no_reload {
            buttons.push(("confirm reload", "Reload", Look::Plain));
        }
        buttons.push(("confirm yes", yes, Look::Danger));
        let mut clicked = None;
        for (name, label, look) in buttons {
            let w = self.measure(TEXT, label) + self.u(22.0);
            x -= w;
            if self.button(name, Rect::new(x, y, w, self.u(24.0)), label, look) {
                clicked = Some(name);
            }
            x -= self.u(6.0);
        }
        self.text(
            Rect::new(x0, y, x - x0 - self.u(6.0), self.u(24.0)),
            TEXT,
            self.t.accent,
            Align::Left,
            &words,
        );
        match clicked {
            Some("confirm no") => self.s.confirm = None,
            Some("confirm reload") => {
                self.s.confirm = None;
                self.reload(true);
            }
            Some("confirm yes") => {
                self.s.confirm = None;
                match c.clone() {
                    Confirm::Discard(Then::Open(n)) => self.s.ask(LootEditRequest::Open(n)),
                    Confirm::Discard(Then::Reload) => self.reload(true),
                    Confirm::Discard(Then::Name(n)) => self.start_naming(n, true),
                    Confirm::Conflict => self.save(true),
                    Confirm::Replace(n) => {
                        if let Some(doc) = self.s.doc.clone() {
                            self.s.ask(LootEditRequest::SaveAs {
                                name: n,
                                doc,
                                replace: true,
                            });
                        }
                    }
                    Confirm::Delete => {
                        if let Some(f) = self.s.file.clone() {
                            self.s.ask(LootEditRequest::Delete(f));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn name_box(&mut self, n: Naming, x0: f32, y: f32, bar: Rect) {
        let h = self.u(24.0);
        let label = n.label();
        let lw = self.measure(TEXT, label) + self.u(10.0);
        self.text(
            Rect::new(x0, y, lw, h),
            TEXT,
            self.t.text,
            Align::Left,
            label,
        );
        let cancel_w = self.measure(TEXT, "Cancel") + self.u(22.0);
        let go_w = self.measure(TEXT, n.button()) + self.u(22.0);
        let cancel = Rect::new(bar.right() - self.u(8.0) - cancel_w, y, cancel_w, h);
        let go = Rect::new(cancel.x - self.u(6.0) - go_w, y, go_w, h);
        let br = Rect::new(x0 + lw, y, go.x - self.u(8.0) - x0 - lw, h);
        self.note("name box", br);
        // The name offered stays all selected until the player types or clicks, so typing
        // replaces it.
        if self.s.name_fresh {
            if self.ctx.input.down[0] {
                self.s.name_fresh = false;
            } else {
                let len = self.s.name_typed.chars().count();
                self.ctx.input.edit.anchor = 0;
                self.ctx.input.edit.caret = len;
            }
        }
        let before = self.s.name_typed.clone();
        let entered = kit::text_box(
            self.p,
            self.ctx,
            br,
            &mut self.s.name_typed,
            &mut self.s.focus,
            NAME_BOX,
        );
        if self.s.name_typed != before {
            self.s.name_fresh = false;
        }
        let typed = self.s.name_typed.trim().to_owned();
        let look = if typed.is_empty() {
            Look::Greyed("Type a name first.")
        } else {
            Look::Plain
        };
        let go_click = self.button("name go", go, n.button(), look);
        if self.button("name cancel", cancel, "Cancel", Look::Plain) {
            self.s.naming = None;
            self.s.focus = 0;
            return;
        }
        if (go_click || entered) && !typed.is_empty() {
            self.s.focus = 0;
            self.s.naming = None;
            match n {
                Naming::New => self.s.ask(LootEditRequest::New(typed)),
                Naming::SaveAs => {
                    if let Some(doc) = self.s.doc.clone() {
                        self.s.ask(LootEditRequest::SaveAs {
                            name: typed,
                            doc,
                            replace: false,
                        });
                    }
                }
                Naming::Rename => {
                    if let Some(from) = self.s.file.clone() {
                        self.s.ask(LootEditRequest::Rename { from, to: typed });
                    }
                }
            }
        }
    }

    // ---- What the bars do ----

    fn save(&mut self, force: bool) {
        if let (Some(name), Some(doc)) = (self.s.file.clone(), self.s.doc.clone()) {
            self.s.ask(LootEditRequest::Save { name, doc, force });
        }
    }

    fn reload(&mut self, now: bool) {
        let Some(f) = self.s.file.clone() else {
            return;
        };
        if self.s.dirty() && !now {
            self.s.confirm = Some(Confirm::Discard(Then::Reload));
        } else {
            self.s.ask(LootEditRequest::Open(f));
        }
    }

    fn start_naming(&mut self, n: Naming, dropped: bool) {
        if n == Naming::New && self.s.dirty() && !dropped {
            self.s.confirm = Some(Confirm::Discard(Then::Name(n)));
            return;
        }
        self.s.name_typed = match (n, &self.s.file) {
            (Naming::New, _) | (_, None) => String::new(),
            (_, Some(f)) => f.trim_end_matches(".utl").to_owned(),
        };
        self.s.naming = Some(n);
        self.s.focus = NAME_BOX;
        self.s.name_fresh = true;
    }

    /// A new rule at `at` (else the end), opened.
    fn add_rule(&mut self, at: Option<usize>) {
        let Some(doc) = self.doc() else { return };
        let rule = LootRule::new("New rule", doc.version);
        let at = at.unwrap_or(doc.rules.len()).min(doc.rules.len());
        doc.rules.insert(at, rule);
        self.s.selected = Some(at);
        self.s.page = Page::Rule(at);
        self.s.search.clear();
        self.s.filter = None;
        self.s
            .say("A new rule keeps every item until it has requirements.");
    }

    // ---- The Rules page ----

    pub(super) fn rules_page(&mut self, area: Rect) {
        let Some(doc) = self.s.doc.clone() else {
            let words = if self.s.waiting {
                "Reading the profile..."
            } else {
                "Choose a profile above, or make one with File, New."
            };
            self.text(area, TEXT, self.t.dim, Align::Centre, words);
            return;
        };
        let x = area.x + self.u(8.0);
        let w = area.w - self.u(16.0);
        let row = self.u(30.0);
        let shown = model::shown_rules(&doc, &self.s.search, self.s.filter);
        let filtered = shown.len() != doc.rules.len();
        // The columns.
        let cols = Cols::new(self, x, w);
        let hy = area.y;
        let head = self.t.dim;
        for (r, label) in [
            (cols.on, "On"),
            (cols.at, "#"),
            (cols.action, "Action"),
            (cols.name, "Name"),
            (cols.words, "Requirements (all must match)"),
            (cols.items, "Items"),
        ] {
            self.text(
                Rect::new(r.0, hy, r.1, self.u(20.0)),
                SMALL,
                head,
                Align::Left,
                label,
            );
        }
        let list = Rect::new(
            area.x,
            hy + self.u(22.0),
            area.w,
            area.bottom() - hy - self.u(22.0),
        );
        if doc.rules.is_empty() {
            self.text(
                list,
                TEXT,
                self.t.dim,
                Align::Centre,
                "No rules yet: + Add rule makes one. Items no rule matches are not looted.",
            );
            return;
        }
        if shown.is_empty() {
            self.text(
                list,
                TEXT,
                self.t.dim,
                Align::Centre,
                "No rule matches the search.",
            );
            return;
        }
        let mut offset = self.s.list_scroll;
        kit::scroll(self.p, self.ctx, list, f(shown.len()) * row, &mut offset);
        self.s.list_scroll = offset;
        let first = first_row(offset, row);
        let fit = usize::try_from(pyreal_primitives::num::to_i32((list.h / row).floor()))
            .unwrap_or(1)
            .max(1);
        let counts = self.counts(doc.rules.len());
        for (n, at) in shown.iter().skip(first).take(fit).enumerate() {
            let r = Rect::new(area.x, list.y + row * f(n), area.w - self.u(14.0), row);
            if self.rule_row(r, &cols, *at, &doc, &counts[*at], filtered) {
                break;
            }
        }
    }

    /// How many of the items tried each rule decides now.
    fn counts(&self, rules: usize) -> Vec<Vec<String>> {
        let mut out = vec![Vec::new(); rules];
        if let Some(t) = &self.s.tested {
            for it in &t.items {
                if let Verdict::Rule(i) = it.verdict {
                    if let Some(c) = out.get_mut(i) {
                        c.push(it.name.clone());
                    }
                }
            }
        }
        out
    }

    /// One rule's row: `true` when the list changed under it.
    #[allow(clippy::too_many_arguments)]
    fn rule_row(
        &mut self,
        r: Rect,
        cols: &Cols,
        at: usize,
        doc: &model::LootDoc,
        items: &[String],
        filtered: bool,
    ) -> bool {
        let rule = &doc.rules[at];
        let n = doc.rules.len();
        let (pad, pads) = (self.u(3.0), self.u(6.0));
        let k = |c: (f32, f32)| Rect::new(c.0, r.y + pad, c.1, r.h - pads);
        if self.s.selected == Some(at) {
            self.fill(r, Theme::a(self.t.accent, 0.2));
        } else if self.ctx.over_quiet(&r) {
            self.fill(r, OVER_WASH);
        }
        let on = rule.enabled();
        if let Some(now) = self.check(&format!("on {at}"), k(cols.on), on, true) {
            if let Some(d) = self.doc() {
                d.rules[at].set_enabled(now);
            }
        }
        if self.ctx.over_quiet(&k(cols.on)) {
            self.tip(
                "On",
                &["Off, the rule never matches; it stays in the file, as VTank switches it off."],
            );
        }
        // Its place, typed to move it.
        let place = (at + 1).to_string();
        if let Some(t) = self.typed(
            &format!("at {at}"),
            &format!("at {at}"),
            k(cols.at),
            &place,
            self.t.text,
            Align::Centre,
        ) {
            match t.trim().parse::<usize>() {
                Ok(to) if filtered => {
                    let _ = to;
                    self.s.say_bad(REORDER_FILTERED);
                }
                Ok(to) if to >= 1 => {
                    if let Some(d) = self.doc() {
                        let to = d.move_rule(at, to - 1);
                        self.s.selected = to;
                    }
                    return true;
                }
                _ => self
                    .s
                    .say_bad("Type the place to move the rule to: 1 is first."),
            }
        }
        if self.ctx.over_quiet(&k(cols.at)) {
            self.tip("Place", &["Type a number to move the rule there. The first rule an item meets decides it."]);
        }
        let colour = action_colour(rule.action, &self.t);
        if self.choice(
            &format!("action {at}"),
            k(cols.action),
            &rule.action_name(),
            colour,
        ) {
            self.open_popup(Pop::Action(at), k(cols.action));
        }
        let name_colour = if on { self.t.text } else { self.t.faint };
        let nr = Rect::new(cols.name.0, r.y, cols.name.1, r.h);
        let wr = Rect::new(cols.words.0, r.y, cols.words.1, r.h);
        let (over_n, click_n) = self.hit(&format!("rule {at}"), nr, true);
        let (_, click_w) = self.hit(&format!("words {at}"), wr, true);
        let _ = over_n;
        self.text(nr, TEXT, name_colour, Align::Left, &rule.name);
        self.text(wr, SMALL, self.t.dim, Align::Left, &rule.words());
        if click_n || click_w {
            self.s.selected = Some(at);
            self.s.page = Page::Rule(at);
            self.s.rule_scroll = 0.0;
            return true;
        }
        let ir = Rect::new(cols.items.0, r.y, cols.items.1, r.h);
        let count = if items.is_empty() {
            "-".to_owned()
        } else {
            items.len().to_string()
        };
        self.text(ir, TEXT, self.t.text, Align::Centre, &count);
        if !items.is_empty() && self.ctx.over_quiet(&ir) {
            let lines: Vec<&str> = items.iter().take(12).map(String::as_str).collect();
            self.tip("This rule decides these items now", &lines);
        }
        // Up, down, copy, remove.
        let mut bx = cols.buttons;
        let s = self.u(26.0);
        let br = |x: f32| Rect::new(x, r.y + pad, s, r.h - pads);
        let still = |why: &'static str, can: bool| {
            if can {
                Look::Plain
            } else {
                Look::Greyed(why)
            }
        };
        let up = if filtered {
            Look::Greyed(REORDER_FILTERED)
        } else {
            still("It is the first rule.", at > 0)
        };
        if self.button(&format!("up {at}"), br(bx), "^", up) {
            if let Some(d) = self.doc() {
                self.s.selected = d.move_rule(at, at - 1);
            }
            return true;
        }
        bx += s + self.u(3.0);
        let down = if filtered {
            Look::Greyed(REORDER_FILTERED)
        } else {
            still("It is the last rule.", at + 1 < n)
        };
        if self.button(&format!("down {at}"), br(bx), "v", down) {
            if let Some(d) = self.doc() {
                self.s.selected = d.move_rule(at, at + 1);
            }
            return true;
        }
        bx += s + self.u(3.0);
        if self.button(&format!("copy {at}"), br(bx), "+", Look::Plain) {
            if let Some(d) = self.doc() {
                self.s.selected = d.duplicate(at);
            }
            self.s.say("Rule copied below it.");
            return true;
        }
        if self.ctx.over_quiet(&br(bx)) {
            self.tip("Duplicate", &["Copies the rule below it."]);
        }
        bx += s + self.u(3.0);
        if self.button(&format!("remove {at}"), br(bx), "x", Look::Danger) {
            let name = rule.name.clone();
            if let Some(d) = self.doc() {
                d.rules.remove(at);
            }
            self.s.selected = None;
            self.s.say(format!(
                "Removed {name}. Save to keep it so, or Reload to have it back."
            ));
            return true;
        }
        if self.ctx.over_quiet(&br(bx)) {
            self.tip(
                "Remove",
                &["Removes the rule. Nothing is written until Save."],
            );
        }
        false
    }

    // ---- A rule's page ----

    #[allow(clippy::too_many_lines)]
    pub(super) fn rule_page(&mut self, area: Rect, i: usize, data: &Data) {
        let Some(doc) = self.s.doc.clone() else {
            self.s.page = Page::Rules;
            return;
        };
        let Some(rule) = doc.rules.get(i).cloned() else {
            self.s.page = Page::Rules;
            return;
        };
        if self.s.rule_was.as_ref().map(|(j, _)| *j) != Some(i) {
            self.s.rule_was = Some((i, rule.clone()));
        }
        let n = doc.rules.len();
        let x0 = area.x + self.u(8.0);
        let right = area.right() - self.u(8.0);
        let h = self.u(24.0);
        let mut y = area.y;
        // The header.
        let (r, back) = self.button_at("back", x0, y, "< Rules", Look::Plain, "Back to the list.");
        if back {
            self.s.page = Page::Rules;
            return;
        }
        let mut x = r.right() + self.u(10.0);
        let title = format!("Rule {} of {n}", i + 1);
        let tw = self.measure(TEXT, &title) + self.u(10.0);
        self.text(
            Rect::new(x, y, tw, h),
            TEXT,
            self.t.accent,
            Align::Left,
            &title,
        );
        x += tw;
        let prev = if i > 0 {
            Look::Plain
        } else {
            Look::Greyed("It is the first rule.")
        };
        let (r, click) = self.button_at("previous", x, y, "Previous", prev, "");
        if click {
            self.s.page = Page::Rule(i - 1);
            self.s.selected = Some(i - 1);
            return;
        }
        x = r.right() + self.u(4.0);
        let next = if i + 1 < n {
            Look::Plain
        } else {
            Look::Greyed("It is the last rule.")
        };
        let (r, click) = self.button_at("next", x, y, "Next", next, "");
        if click {
            self.s.page = Page::Rule(i + 1);
            self.s.selected = Some(i + 1);
            return;
        }
        x = r.right() + self.u(10.0);
        let was = self.s.rule_was.as_ref().map(|(_, r)| r.clone());
        let revert = if was.as_ref() == Some(&rule) {
            Look::Greyed("Nothing has changed since this page opened.")
        } else {
            Look::Plain
        };
        let (r, click) = self.button_at(
            "revert",
            x,
            y,
            "Revert",
            revert,
            "Puts the rule back as it was when this page opened.",
        );
        if click {
            if let (Some(w), Some(d)) = (was, self.doc()) {
                d.rules[i] = w;
            }
            return;
        }
        x = r.right() + self.u(4.0);
        let (r, click) = self.button_at(
            "duplicate",
            x,
            y,
            "Duplicate",
            Look::Plain,
            "Copies the rule below it and opens the copy.",
        );
        if click {
            if let Some(d) = self.doc() {
                if let Some(at) = d.duplicate(i) {
                    self.s.page = Page::Rule(at);
                    self.s.selected = Some(at);
                }
            }
            return;
        }
        x = r.right() + self.u(4.0);
        let (_, click) = self.button_at(
            "delete rule",
            x,
            y,
            "Remove",
            Look::Danger,
            "Removes the rule. Nothing is written until Save.",
        );
        if click {
            if let Some(d) = self.doc() {
                d.rules.remove(i);
            }
            self.s.page = Page::Rules;
            self.s.selected = None;
            self.s.say(format!(
                "Removed {}. Save to keep it so, or Reload to have it back.",
                rule.name
            ));
            return;
        }
        y += h + self.u(10.0);
        // Name, action, Keep #, on.
        self.text(
            Rect::new(x0, y, self.u(48.0), h),
            TEXT,
            self.t.dim,
            Align::Left,
            "Name",
        );
        let nr = Rect::new(x0 + self.u(50.0), y, self.u(300.0), h);
        if let Some(t) = self.typed(
            "rule name",
            &format!("name {i}"),
            nr,
            &rule.name,
            self.t.accent,
            Align::Left,
        ) {
            if let Some(d) = self.doc() {
                d.rules[i].name = t.trim().to_owned();
            }
        }
        let mut x = nr.right() + self.u(14.0);
        self.text(
            Rect::new(x, y, self.u(52.0), h),
            TEXT,
            self.t.dim,
            Align::Left,
            "Action",
        );
        x += self.u(54.0);
        let ar = Rect::new(x, y, self.u(130.0), h);
        let label = model::action_name(rule.action, None);
        if self.choice(
            "rule action",
            ar,
            &label,
            action_colour(rule.action, &self.t),
        ) {
            self.open_popup(Pop::Action(i), ar);
        }
        x = ar.right() + self.u(10.0);
        if rule.action == KEEP_UP_TO {
            self.text(
                Rect::new(x, y, self.u(70.0), h),
                TEXT,
                self.t.dim,
                Align::Left,
                "Keep up to",
            );
            x += self.u(72.0);
            let count = rule.keep_count.unwrap_or(1);
            let kr = Rect::new(x, y, self.u(130.0), h);
            if let Some(v) = self.number("keep count", kr, count, 0) {
                if let Some(d) = self.doc() {
                    d.rules[i].keep_count = Some(v);
                }
            }
            if self.ctx.over_quiet(&kr) {
                self.tip("Keep up to", &["Loots the item until you carry this many."]);
            }
            x += self.u(140.0);
        }
        let cr = Rect::new(x, y, self.u(22.0), h);
        if let Some(on) = self.check("rule on", cr, rule.enabled(), true) {
            if let Some(d) = self.doc() {
                d.rules[i].set_enabled(on);
            }
        }
        self.text(
            Rect::new(x + self.u(26.0), y, self.u(40.0), h),
            TEXT,
            self.t.text,
            Align::Left,
            "On",
        );
        y += h + self.u(6.0);
        if let Some(e) = rule.expr.as_deref().filter(|e| !e.trim().is_empty()) {
            let line = format!("Custom expression: {e}");
            let r = Rect::new(x0, y, right - x0, self.u(18.0));
            self.text(r, SMALL, self.t.faint, Align::Left, &line);
            if self.ctx.over_quiet(&r) {
                self.tip(
                    "Custom expression",
                    &["VTank and Pyreal don't use it. It is kept as it is."],
                );
            }
            y += self.u(20.0);
        }
        // What the test says of the item tried.
        let focus = self.s.tested.as_ref().and_then(|t| t.focus.clone());
        let tried = match (&focus, self.focus(data)) {
            (Some(fc), Some(id)) if fc.id == id => {
                let verdict = match fc.verdict {
                    Verdict::Rule(r) if r == i => "this rule decides it".to_owned(),
                    Verdict::Rule(r) => format!("rule {} decides it", r + 1),
                    Verdict::Appraise => "it needs an appraisal first".to_owned(),
                    Verdict::Nothing => "no rule matches it".to_owned(),
                };
                format!("Tried on {}: {verdict}.", fc.name)
            }
            _ => {
                "Select an item, or click one on Your Items, to try it requirement by requirement."
                    .to_owned()
            }
        };
        self.text(
            Rect::new(x0, y, right - x0, self.u(20.0)),
            SMALL,
            self.t.dim,
            Align::Left,
            &tried,
        );
        y += self.u(24.0);
        self.text(
            Rect::new(x0, y, right - x0, self.u(20.0)),
            TEXT,
            self.t.text,
            Align::Left,
            "Requirements: an item must meet them all.",
        );
        y += self.u(24.0);
        // The requirements.
        let listed: Vec<usize> = rule.listed().map(|(j, _)| j).collect();
        let row = self.u(30.0);
        let words_h = self.u(40.0);
        let list = Rect::new(
            area.x,
            y,
            area.w,
            (area.bottom() - y - words_h - h - self.u(10.0)).max(row),
        );
        let mut offset = self.s.rule_scroll;
        kit::scroll(self.p, self.ctx, list, f(listed.len()) * row, &mut offset);
        self.s.rule_scroll = offset;
        let first = first_row(offset, row);
        let fit = usize::try_from(pyreal_primitives::num::to_i32((list.h / row).floor()))
            .unwrap_or(1)
            .max(1);
        if listed.is_empty() {
            self.text(
                list,
                TEXT,
                self.t.dim,
                Align::Centre,
                "No requirements: this rule matches every item.",
            );
        }
        let marks: Option<Vec<Option<bool>>> = focus
            .as_ref()
            .filter(|fc| Some(fc.id) == self.focus(data))
            .and_then(|fc| fc.reqs.get(i).cloned());
        for (n, j) in listed.iter().skip(first).take(fit).enumerate() {
            let r = Rect::new(x0, list.y + row * f(n), list.w - self.u(30.0), row);
            let mark = marks.as_ref().and_then(|m| m.get(*j).copied());
            if self.req_row(r, i, *j, &rule, mark) {
                break;
            }
        }
        // Add, and the rule in words.
        let ay = list.bottom() + self.u(6.0);
        let (r, click) = self.button_at(
            "add requirement",
            x0,
            ay,
            "+ Add requirement",
            Look::Plain,
            "Ready-made requirements first, then every VTank type. Type to filter the list.",
        );
        if click {
            self.open_popup(Pop::Add(i), r);
        }
        let words = format!("In words: {}", rule.words());
        let style = self.style(SMALL, self.t.dim);
        let mut wy = r.bottom() + self.u(6.0);
        for l in self.p.wrap(&style, &words, right - x0).into_iter().take(2) {
            self.p.text(&style, x0, wy, &l);
            wy += self.u(16.0);
        }
        self.s.texts.push(words);
    }

    /// One requirement's row: `true` when the list changed under it.
    fn req_row(
        &mut self,
        r: Rect,
        i: usize,
        j: usize,
        rule: &LootRule,
        mark: Option<Option<bool>>,
    ) -> bool {
        let q = &rule.reqs[j];
        let h = r.h - self.u(6.0);
        let y = r.y + self.u(3.0);
        let mut x = r.x;
        let never = model::never_matches(q.ty);
        let tw = self.u(210.0);
        let type_colour = if never.is_some() {
            self.t.faint
        } else {
            self.t.text
        };
        self.text(
            Rect::new(x, y, tw, h),
            TEXT,
            type_colour,
            Align::Left,
            &model::type_name(q.ty),
        );
        x += tw + self.u(6.0);
        let buttons = self.u(26.0) * 3.0 + self.u(6.0);
        let mark_w = self.u(110.0);
        let fields_right = r.right() - buttons - mark_w - self.u(8.0);
        match model::fields(q.ty) {
            Some(fields) => {
                for (k, (label, kind)) in fields.iter().enumerate() {
                    let lw = self.measure(SMALL, label) + self.u(6.0);
                    self.text(
                        Rect::new(x, y, lw, h),
                        SMALL,
                        self.t.dim,
                        Align::Left,
                        label,
                    );
                    x += lw;
                    let w = match kind {
                        Kind::Pattern => self.u(170.0),
                        Kind::Whole | Kind::Number | Kind::YesNo => self.u(80.0),
                        _ => self.u(160.0),
                    }
                    .min((fields_right - x).max(self.u(40.0)));
                    let br = Rect::new(x, y, w, h);
                    self.line_box(br, i, j, k, *kind, q);
                    x += w + self.u(8.0);
                }
            }
            None => {
                let raw = q.lines.join(" | ");
                let rr = Rect::new(x, y, (fields_right - x).max(self.u(40.0)), h);
                self.text(
                    rr,
                    SMALL,
                    self.t.faint,
                    Align::Left,
                    &format!("Kept as it is: {raw}"),
                );
                self.note(&format!("kept {j}"), rr);
            }
        }
        if let Some(why) = never {
            let rr = Rect::new(r.x, y, tw, h);
            if self.ctx.over_quiet(&rr) {
                self.tip(&model::type_name(q.ty), &[why]);
            }
        }
        // What the item tried makes of it.
        let mr = Rect::new(r.right() - buttons - mark_w, y, mark_w, h);
        let (words, colour) = match mark {
            Some(Some(true)) => ("Met", self.t.accent),
            Some(Some(false)) => ("Not met", RED),
            Some(None) => ("Needs appraisal", self.t.accent),
            None => ("", self.t.dim),
        };
        self.text(mr, SMALL, colour, Align::Centre, words);
        // Up, down, remove.
        let listed: Vec<usize> = rule.listed().map(|(n, _)| n).collect();
        let place = listed.iter().position(|n| *n == j).unwrap_or(0);
        let s = self.u(26.0);
        let mut bx = r.right() - buttons;
        let br = |x: f32| Rect::new(x, y, s, h);
        let up = if place > 0 {
            Look::Plain
        } else {
            Look::Greyed("It is the first requirement.")
        };
        if self.button(&format!("req up {j}"), br(bx), "^", up) {
            let other = listed[place - 1];
            if let Some(d) = self.doc() {
                d.rules[i].reqs.swap(j, other);
            }
            return true;
        }
        bx += s + self.u(3.0);
        let down = if place + 1 < listed.len() {
            Look::Plain
        } else {
            Look::Greyed("It is the last requirement.")
        };
        if self.button(&format!("req down {j}"), br(bx), "v", down) {
            let other = listed[place + 1];
            if let Some(d) = self.doc() {
                d.rules[i].reqs.swap(j, other);
            }
            return true;
        }
        bx += s + self.u(3.0);
        if self.button(&format!("req remove {j}"), br(bx), "x", Look::Danger) {
            if let Some(d) = self.doc() {
                d.rules[i].reqs.remove(j);
            }
            return true;
        }
        false
    }

    /// The box of line `k` of requirement `j` of rule `i`.
    fn line_box(&mut self, br: Rect, i: usize, j: usize, k: usize, kind: Kind, q: &model::LootReq) {
        let name = format!("req {j} line {k}");
        let listed = match kind {
            Kind::LongKey
            | Kind::DoubleKey
            | Kind::StringKey
            | Kind::Class
            | Kind::Skill
            | Kind::YesNo => true,
            Kind::LongValue => model::whole(q.lines.get(k + 1))
                .and_then(vocab::values_of)
                .is_some(),
            _ => false,
        };
        let shown = model::shown(kind, q, k);
        if listed {
            if self.choice(&name, br, &shown, self.t.accent) {
                self.open_popup(Pop::Line(i, j, k, kind), br);
            }
            return;
        }
        let colour = self.t.accent;
        let align = if kind == Kind::Pattern {
            Align::Left
        } else {
            Align::Right
        };
        if let Some(t) = self.typed(
            &name,
            &format!("line {i} {j} {k}"),
            br,
            &shown,
            colour,
            align,
        ) {
            match model::typed(kind, &t) {
                Ok(v) => self.set_line(i, j, k, v),
                Err(why) => self.s.say_bad(why),
            }
        }
        if kind == Kind::Pattern && self.ctx.over_quiet(&br) {
            self.tip("Pattern", &["A regular expression, matched ignoring case, as VTank matches it. Empty matches anything."]);
        }
    }

    fn set_line(&mut self, i: usize, j: usize, k: usize, v: String) {
        if let Some(q) = self
            .doc()
            .and_then(|d| d.rules.get_mut(i))
            .and_then(|r| r.reqs.get_mut(j))
        {
            while q.lines.len() <= k {
                q.lines.push(String::new());
            }
            q.lines[k] = v;
        }
    }

    // ---- Your Items ----

    pub(super) fn items_page(&mut self, area: Rect, data: &Data) {
        let x0 = area.x + self.u(8.0);
        let w = area.w - self.u(16.0);
        let mut y = area.y;
        if self.s.doc.is_none() {
            self.text(
                area,
                TEXT,
                self.t.dim,
                Align::Centre,
                "Open a profile to try it on your items.",
            );
            return;
        }
        let Some(t) = self.s.tested.clone() else {
            self.text(
                area,
                TEXT,
                self.t.dim,
                Align::Centre,
                "Trying the profile on your items...",
            );
            return;
        };
        if let Some(e) = &t.error {
            self.text(Rect::new(x0, y, w, self.u(22.0)), TEXT, RED, Align::Left, e);
            return;
        }
        let rules = self
            .s
            .doc
            .as_ref()
            .map(|d| d.rules.clone())
            .unwrap_or_default();
        let mut tally: Vec<(String, usize)> = Vec::new();
        for it in &t.items {
            let key = match it.verdict {
                Verdict::Rule(r) => rules
                    .get(r)
                    .map_or_else(|| "Rule".to_owned(), |r| model::action_name(r.action, None)),
                Verdict::Appraise => "Needs appraisal".to_owned(),
                Verdict::Nothing => "Not looted".to_owned(),
            };
            match tally.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 += 1,
                None => tally.push((key, 1)),
            }
        }
        let summary = if t.items.is_empty() {
            "No items in your packs or the open corpse or chest.".to_owned()
        } else {
            tally
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(" | ")
        };
        self.text(
            Rect::new(x0, y, w, self.u(20.0)),
            TEXT,
            self.t.text,
            Align::Left,
            &summary,
        );
        y += self.u(22.0);
        let hint = "The profile as edited, unsaved, on what you carry and the open corpse or chest. Click an item to see why.";
        self.text(
            Rect::new(x0, y, w, self.u(18.0)),
            SMALL,
            self.t.dim,
            Align::Left,
            hint,
        );
        y += self.u(22.0);
        let selected = data.target.clone();
        if let Some((id, name)) = selected {
            let line = format!("Selected: {name}. A rule's page tries it.");
            let r = Rect::new(x0, y, w * 0.7, self.u(20.0));
            self.text(r, SMALL, self.t.accent, Align::Left, &line);
            let (_, click) = self.button_at(
                "try selected",
                x0 + w * 0.7,
                y - self.u(2.0),
                "Try the selected item",
                Look::Plain,
                "Tries the item selected in the world or a pack.",
            );
            if click {
                self.s.focus_item = Some(id);
                self.open_deciding(&t, id);
            }
            y += self.u(26.0);
        }
        let row = self.u(26.0);
        let list = Rect::new(area.x, y, area.w, area.bottom() - y);
        let mut offset = self.s.items_scroll;
        kit::scroll(self.p, self.ctx, list, f(t.items.len()) * row, &mut offset);
        self.s.items_scroll = offset;
        let first = first_row(offset, row);
        let fit = usize::try_from(pyreal_primitives::num::to_i32((list.h / row).floor()))
            .unwrap_or(1)
            .max(1);
        for (n, it) in t.items.iter().skip(first).take(fit).enumerate() {
            let r = Rect::new(x0, list.y + row * f(n), w - self.u(14.0), row);
            let (over, click) = self.hit(&format!("item {}", it.id), r, true);
            if self.s.focus_item == Some(it.id) {
                self.fill(r, Theme::a(self.t.accent, 0.2));
            } else if over {
                self.fill(r, OVER_WASH);
            }
            let nw = r.w * 0.38;
            let pw = r.w * 0.2;
            self.text(
                Rect::new(r.x, r.y, nw, r.h),
                TEXT,
                self.t.text,
                Align::Left,
                &it.name,
            );
            self.text(
                Rect::new(r.x + nw, r.y, pw, r.h),
                SMALL,
                self.t.dim,
                Align::Left,
                &it.place,
            );
            let (verdict, colour) = match it.verdict {
                Verdict::Rule(i) => (
                    rules.get(i).map_or_else(String::new, |r| {
                        format!("{}: rule {}, {}", r.action_name(), i + 1, r.name)
                    }),
                    rules
                        .get(i)
                        .map_or(self.t.text, |r| action_colour(r.action, &self.t)),
                ),
                Verdict::Appraise => ("Needs an appraisal first".to_owned(), self.t.accent),
                Verdict::Nothing => ("Not looted: no rule matches".to_owned(), self.t.faint),
            };
            self.text(
                Rect::new(r.x + nw + pw, r.y, r.w - nw - pw, r.h),
                TEXT,
                colour,
                Align::Left,
                &verdict,
            );
            if click {
                self.s.focus_item = Some(it.id);
                self.open_deciding(&t, it.id);
                return;
            }
        }
    }

    /// The rule that decides item `id`, opened.
    fn open_deciding(&mut self, t: &super::LootTestView, id: u32) {
        if let Some(Verdict::Rule(r)) = t.items.iter().find(|x| x.id == id).map(|x| x.verdict) {
            self.s.page = Page::Rule(r);
            self.s.selected = Some(r);
        } else {
            self.s
                .say("No rule takes it. Open a rule to see what it lacks.");
        }
    }

    // ---- The lists ----

    fn open_popup(&mut self, pop: Pop, anchor: Rect) {
        self.s.popup = Some(Popup { pop, anchor });
        self.s.popup_rect = None;
        self.s.popup_scroll = 0.0;
        self.s.popup_filter.clear();
        self.s.focus = 0;
    }

    /// Takes the pointer from what lies under a list before it is drawn; a press beside the list
    /// closes it and presses nothing else.
    pub(super) fn cover(&mut self) -> Option<Covered> {
        let r = self.s.popup.as_ref().and(self.s.popup_rect)?;
        let input = &mut *self.ctx.input;
        if r.contains(input.mouse.0, input.mouse.1) {
            let covered = Covered {
                pressed: input.pressed,
                mouse: input.mouse,
                wheel: input.wheel,
            };
            input.pressed = [false; 3];
            input.mouse = (-1.0e6, -1.0e6);
            input.wheel = 0.0;
            return Some(covered);
        }
        if input.pressed[0] || input.pressed[1] {
            input.pressed = [false; 3];
            input.captured = true;
            self.s.popup = None;
            if self.s.focus == FILTER_BOX {
                self.s.focus = 0;
            }
        }
        None
    }

    pub(super) fn popup(&mut self, body: Rect, covered: Option<Covered>, data: &Data) {
        if let Some(c) = covered {
            let input = &mut *self.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            self.tip = None;
        }
        let Some(popup) = self.s.popup.clone() else {
            return;
        };
        let (items, numbers) = self.items_of(&popup.pop, data);
        let Some(key) = self.list_popup(body, popup.anchor, &items, numbers) else {
            return;
        };
        self.s.popup = None;
        if self.s.focus == FILTER_BOX {
            self.s.focus = 0;
        }
        self.picked(&popup.pop, &key);
    }

    /// A list's lines, and whether a number typed into its filter may be chosen.
    fn items_of(&self, pop: &Pop, data: &Data) -> (Vec<Item>, bool) {
        let doc = self.s.doc.as_ref();
        let choices = |c: vocab::Choices, at: Option<i64>| -> Vec<Item> {
            c.into_iter()
                .map(|(k, n)| Item::new(k.to_string(), format!("{n}  ({k})"), Some(k) == at))
                .collect()
        };
        match pop {
            Pop::Profiles => {
                let items: Vec<Item> = data
                    .profiles
                    .iter()
                    .map(|p| {
                        let in_use = data
                            .in_use
                            .as_deref()
                            .is_some_and(|u| u.eq_ignore_ascii_case(p));
                        let label = if in_use {
                            format!("{p}   (in use)")
                        } else {
                            p.clone()
                        };
                        Item::new(p.clone(), label, self.s.file.as_deref() == Some(p.as_str()))
                    })
                    .collect();
                (items, false)
            }
            Pop::FileMenu => {
                let open = self.s.file.is_some();
                let mut items = vec![
                    Item::new("new", "New...", false),
                    Item::new("save as", "Save As...", false),
                    Item::new("rename", "Rename...", false),
                    Item::new("delete", "Move to Deleted...", false),
                    Item::new("reload", "Reload from disk", false),
                ];
                for it in items.iter_mut().skip(1) {
                    if !open {
                        it.not = Some(NOTHING_OPEN);
                    }
                }
                (items, false)
            }
            Pop::Action(i) => {
                let at = doc.and_then(|d| d.rules.get(*i)).map(|r| r.action);
                let items = ACTIONS
                    .iter()
                    .map(|(c, n)| Item::new(c.to_string(), *n, Some(*c) == at))
                    .collect();
                (items, false)
            }
            Pop::Line(i, j, k, kind) => {
                let q = doc
                    .and_then(|d| d.rules.get(*i))
                    .and_then(|r| r.reqs.get(*j));
                let at = q.and_then(|q| model::whole(q.lines.get(*k)));
                let list = match kind {
                    Kind::LongKey => vocab::long_keys(),
                    Kind::DoubleKey => vocab::double_keys(),
                    Kind::StringKey => vocab::string_keys(),
                    Kind::Class => vocab::classes(),
                    Kind::Skill => vocab::skills(),
                    Kind::LongValue => q
                        .and_then(|q| model::whole(q.lines.get(k + 1)))
                        .and_then(vocab::values_of)
                        .unwrap_or_default(),
                    Kind::YesNo => vec![(1, "Yes".to_owned()), (0, "No".to_owned())],
                    _ => Vec::new(),
                };
                (choices(list, at), *kind != Kind::YesNo)
            }
            Pop::Add(_) => {
                let mut items: Vec<Item> = model::TEMPLATES
                    .iter()
                    .enumerate()
                    .map(|(n, (label, _, _))| Item::new(format!("t{n}"), *label, false))
                    .collect();
                items.extend(model::ADDABLE.iter().map(|t| {
                    Item::new(
                        format!("y{t}"),
                        format!("{}  (type {t})", model::type_name(*t)),
                        false,
                    )
                }));
                (items, false)
            }
        }
    }

    /// What a choice from a list does.
    fn picked(&mut self, pop: &Pop, key: &str) {
        match pop {
            Pop::Profiles => self.open_profile(key),
            Pop::FileMenu => match key {
                "new" => self.start_naming(Naming::New, false),
                "save as" => self.start_naming(Naming::SaveAs, false),
                "rename" => self.start_naming(Naming::Rename, false),
                "delete" => self.s.confirm = Some(Confirm::Delete),
                "reload" => self.reload(false),
                _ => {}
            },
            Pop::Action(i) => {
                if let (Ok(code), Some(d)) = (key.parse::<i64>(), self.doc()) {
                    if let Some(r) = d.rules.get_mut(*i) {
                        r.set_action(code);
                    }
                }
            }
            Pop::Line(i, j, k, _) => {
                if let Ok(v) = key.parse::<i64>() {
                    self.set_line(*i, *j, *k, v.to_string());
                }
            }
            Pop::Add(i) => {
                let q = if let Some(n) = key.strip_prefix('t').and_then(|n| n.parse::<usize>().ok())
                {
                    model::TEMPLATES
                        .get(n)
                        .map(|(_, ty, lines)| model::LootReq {
                            ty: *ty,
                            lines: lines.iter().map(|l| (*l).to_owned()).collect(),
                        })
                } else {
                    key.strip_prefix('y')
                        .and_then(|t| t.parse::<i64>().ok())
                        .map(model::blank)
                };
                if let (Some(q), Some(d)) = (q, self.doc()) {
                    if let Some(r) = d.rules.get_mut(*i) {
                        // Before the rule's switch, which stays last.
                        let at = r
                            .reqs
                            .iter()
                            .position(|x| x.ty == model::DISABLED)
                            .unwrap_or(r.reqs.len());
                        r.reqs.insert(at, q);
                    }
                }
            }
        }
    }

    /// A list under `anchor`, with a box to filter it when it is long: the key chosen.
    fn list_popup(
        &mut self,
        body: Rect,
        anchor: Rect,
        items: &[Item],
        numbers: bool,
    ) -> Option<String> {
        let line = self.u(ITEM);
        let filtering = items.len() > ITEMS || numbers;
        let wanted = self.s.popup_filter.trim().to_lowercase();
        let mut shown: Vec<&Item> = items
            .iter()
            .filter(|i| wanted.is_empty() || i.label.to_lowercase().contains(&wanted))
            .collect();
        let typed_number = numbers
            .then(|| wanted.parse::<i64>().ok())
            .flatten()
            .map(|n| Item::new(n.to_string(), format!("Use the number {n}"), false));
        if let Some(t) = &typed_number {
            shown.insert(0, t);
        }
        let lines = shown.len().clamp(1, ITEMS);
        let widest = items
            .iter()
            .map(|i| self.measure(TEXT, &i.label))
            .fold(0.0_f32, f32::max);
        let w = (widest + self.u(48.0))
            .max(anchor.w)
            .max(self.u(200.0))
            .min(self.u(420.0));
        let head = if filtering { line + self.u(6.0) } else { 0.0 };
        let hgt = f(lines) * line + self.u(8.0) + head;
        let x = anchor.x.min(body.right() - w).max(body.x);
        let under = anchor.bottom() + self.u(2.0);
        let y = if under + hgt <= body.bottom() {
            under
        } else if anchor.y - hgt >= body.y {
            anchor.y - hgt - self.u(2.0)
        } else {
            (body.bottom() - hgt).max(body.y)
        };
        let r = Rect::new(x, y, w, hgt);
        self.s.popup_rect = Some(r);
        self.ctx.over_quiet(&r);
        let ground = self.t.bg | 0xFF00_0000;
        self.fill(r, ground);
        self.rim(r, self.t.accent);
        let mut chosen = None;
        if filtering {
            let fr = Rect::new(
                r.x + self.u(4.0),
                r.y + self.u(4.0),
                r.w - self.u(8.0),
                line,
            );
            self.note("list filter", fr);
            if self.s.focus == 0 {
                self.s.focus = FILTER_BOX;
            }
            let entered = kit::text_box(
                self.p,
                self.ctx,
                fr,
                &mut self.s.popup_filter,
                &mut self.s.focus,
                FILTER_BOX,
            );
            if self.s.popup_filter.is_empty() {
                let hint = if numbers {
                    "Type to filter, or a number"
                } else {
                    "Type to filter"
                };
                let inner = Rect::new(fr.x + self.u(8.0), fr.y, fr.w - self.u(12.0), fr.h);
                self.text(inner, SMALL, self.t.faint, Align::Left, hint);
            }
            if entered {
                if let Some(first) = shown.first() {
                    chosen = Some(first.key.clone());
                }
            }
        }
        let area = Rect::new(
            r.x + self.u(4.0),
            r.y + self.u(4.0) + head,
            r.w - self.u(8.0),
            f(lines) * line,
        );
        let mut offset = self.s.popup_scroll;
        kit::scroll(self.p, self.ctx, area, f(shown.len()) * line, &mut offset);
        self.s.popup_scroll = offset;
        let first = first_row(offset, line);
        let narrow = if shown.len() > ITEMS {
            self.u(14.0)
        } else {
            0.0
        };
        for (n, item) in shown.iter().skip(first).take(ITEMS).enumerate() {
            let ir = Rect::new(area.x, area.y + line * f(n), area.w - narrow, line);
            let (over, click) = self.hit(&format!("pick {}", item.label), ir, item.not.is_none());
            if over && item.not.is_none() {
                self.fill(ir, 0x30FF_FFFF);
            }
            let colour = if item.not.is_some() {
                self.t.faint
            } else if item.on {
                self.t.accent
            } else {
                self.t.text
            };
            let inner = Rect::new(ir.x + self.u(8.0), ir.y, ir.w - self.u(12.0), ir.h);
            self.text(inner, TEXT, colour, Align::Left, &item.label);
            if let (true, Some(why)) = (over, item.not) {
                self.tip(&item.label, &[why]);
            }
            if click {
                chosen = Some(item.key.clone());
            }
        }
        chosen
    }
}

/// The columns of the rules list: each one's left and width, and where the buttons start.
struct Cols {
    on: (f32, f32),
    at: (f32, f32),
    action: (f32, f32),
    name: (f32, f32),
    words: (f32, f32),
    items: (f32, f32),
    buttons: f32,
}

impl Cols {
    fn new(pen: &Pen<'_, '_, '_>, x: f32, w: f32) -> Self {
        let u = |v: f32| pen.u(v);
        let on = (x, u(26.0));
        let at = (on.0 + on.1 + u(4.0), u(44.0));
        let action = (at.0 + at.1 + u(6.0), u(104.0));
        let name = (action.0 + action.1 + u(8.0), u(220.0));
        let buttons = x + w - u(14.0) - u(26.0) * 4.0 - u(9.0);
        let items = (buttons - u(52.0), u(46.0));
        let words = (
            name.0 + name.1 + u(8.0),
            items.0 - name.0 - name.1 - u(14.0),
        );
        Self {
            on,
            at,
            action,
            name,
            words,
            items,
            buttons,
        }
    }
}

/// An action's colour in the list: Keep in the accent, Salvage green, Sell blue, the rest plain.
fn action_colour(code: i64, t: &Theme) -> u32 {
    match code {
        1 | KEEP_UP_TO => t.accent,
        2 => 0xFF33_CC66,
        3 => 0xFF8A_C4FF,
        0 => Theme::a(t.text, 0.6),
        _ => t.text,
    }
}
