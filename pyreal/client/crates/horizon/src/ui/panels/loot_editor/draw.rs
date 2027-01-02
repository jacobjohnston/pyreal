//! The Loot Editor's pages, bars and lists, in RynthSuite's flat look.

use pyreal_rynthai_panel::flat::{self, Entry, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::Theme;
use pyreal_rynthai_panel::ui::Face;

use super::model::{self, Kind, LootRule, ACTIONS, KEEP_UP_TO};
use super::pen::{Pen, FORM_ROW, KEY_H, NUMBER, RED, ROW, SIDE};
use super::{
    vocab, Confirm, Data, LootEditRequest, Naming, Page, Pop, Popup, Then, Verdict, FILTER_BOX,
    NAME_BOX, SEARCH_BOX,
};
use crate::draw::Rect;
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

/// How many rows `row` tall fit in `h`, at least one.
fn rows_in(h: f32, row: f32) -> usize {
    usize::try_from(pyreal_primitives::num::to_i32((h / row).floor()))
        .unwrap_or(1)
        .max(1)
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

/// The pages' strip, its labels in lower case: the strip shows them in capitals and names its
/// cells by them (`page rules`, `page items`).
const PAGES: [(&str, Page, &str, &str); 2] = [
    (
        "rules",
        Page::Rules,
        "Rules",
        "The profile's rules, first to last.",
    ),
    (
        "items",
        Page::Items,
        "Items",
        "Tries the profile as edited on the items you carry and in the open corpse or chest.",
    ),
];

/// What Save says while there is nothing to save, and while nothing is open.
const NOTHING_TO_SAVE: &str = "Nothing has changed since it was saved.";
const NOTHING_OPEN: &str = "Open a profile first, or make one with File, New.";
/// What Open Loot Folder does, and how a profile put there is used.
const LOOT_FOLDER: &str =
    "Opens the folder on your computer that holds your loot profiles for this server. To add a \
    loot profile you downloaded, put its .utl file in the folder. The profile appears within a \
    second in the list to the left of the Save button. Choose the profile there, then click the \
    Use for Auto-Loot button.";
const REORDER_FILTERED: &str = "Clear the search and the action filter to move rules.";

/// One line of a list.
struct Item {
    key: String,
    label: String,
    on: bool,
    /// Why it can't be chosen.
    not: Option<&'static str>,
    /// Its tooltip's text, under its label.
    tip: Option<&'static str>,
}

impl Item {
    fn new(key: impl Into<String>, label: impl Into<String>, on: bool) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            on,
            not: None,
            tip: None,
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
const ITEM: f32 = 22.0;
const ITEMS: usize = 14;

impl Pen<'_, '_, '_> {
    // ---- The bars ----

    /// The file bar and the search bar: where the page starts.
    #[allow(clippy::too_many_lines)]
    pub(super) fn toolbar(&mut self, body: Rect, data: &Data) -> f32 {
        let h = self.u(KEY_H);
        let gap = self.u(6.0);
        let x0 = body.x;
        let mut y = body.y;
        let in_use = |f: &str| {
            data.in_use
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case(f))
        };
        // The profile.
        let pr = Rect::new(x0, y, self.u(230.0), h);
        let chosen = self.s.file.as_ref().map(|f| {
            if in_use(f) {
                format!("{f}   (in use)")
            } else {
                f.clone()
            }
        });
        let hint = if data.profiles.is_empty() {
            "No profiles yet"
        } else {
            "Choose a profile"
        };
        self.s
            .texts
            .push(chosen.clone().unwrap_or_else(|| hint.to_owned()));
        if self.choice_hint("profile", pr, chosen.as_deref(), hint) {
            self.open_popup(Pop::Profiles, pr);
        }
        if self.over(&pr) {
            self.tip(
                "Loot profile",
                &["The profile being edited, from the Loot folder. The one Auto-Loot uses says (in use)."],
            );
        }
        let mut x = pr.right() + gap;
        // Save.
        let dirty = self.s.dirty();
        let look = if self.s.doc.is_none() {
            Look::Off(NOTHING_OPEN)
        } else if dirty {
            Look::Lit
        } else {
            Look::Off(NOTHING_TO_SAVE)
        };
        let (r, click) = self.key_at(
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
        let fr = Rect::new(x, y, self.u(74.0), h);
        if self.choice("file menu", fr, "File") {
            self.open_popup(Pop::FileMenu, fr);
        }
        if self.over(&fr) {
            self.tip(
                "File",
                &["New, Save As, Rename, Move to Deleted, Reload and Open Loot Folder."],
            );
        }
        x = fr.right() + gap;
        // Auto-Loot's profile.
        self.use_button(x, y, data);
        if dirty {
            let r = Rect::new(body.right() - self.u(140.0), y, self.u(140.0), h);
            let accent = self.t().accent;
            self.text(r, Face::Narrow10, accent, Align::Right, "Unsaved changes");
        }
        y += h + self.u(6.0);
        // The search and the action filter.
        let sr = Rect::new(x0, y, self.u(230.0), h);
        let entry = Entry::filter("Search names and requirements");
        flat::entry(
            &mut self.ui,
            "search",
            sr,
            &mut self.s.search,
            &mut self.s.focus,
            SEARCH_BOX,
            entry,
        );
        // The pages' strip at the right; the filter as wide as it may be up to it.
        let pw = self.u(2.0 * 70.0);
        let pr = Rect::new(body.right() - pw, y, pw, h);
        let fw = self.u(6.0 * 58.0).min(pr.x - gap - sr.right() - gap);
        let fr = Rect::new(sr.right() + gap, y, fw.max(0.0), h);
        let labels: Vec<&str> = FILTERS.iter().map(|(l, _)| *l).collect();
        let chosen = FILTERS.iter().position(|(_, a)| *a == self.s.filter);
        if let Some(i) = flat::segments(&mut self.ui, "filter", fr, &labels, chosen, None) {
            self.s.filter = FILTERS[i].1;
            self.s.list_scroll = 0.0;
            if self.s.page != Page::Rules {
                self.s.page = Page::Rules;
            }
        }
        for (i, (label, _)) in FILTERS.iter().enumerate() {
            if self.over(&cell(fr, i, FILTERS.len())) {
                self.tip(label, &["Shows only the rules of this action."]);
            }
        }
        // The pages. A rule's page lights Rules, which goes back to the list.
        let labels: Vec<&str> = PAGES.iter().map(|(l, ..)| *l).collect();
        let page = match self.s.page {
            Page::Rule(_) => Page::Rules,
            p => p,
        };
        let chosen = PAGES.iter().position(|(_, p, ..)| *p == page);
        if let Some(i) = flat::tabs(&mut self.ui, "page", pr, &labels, chosen, None) {
            self.s.page = PAGES[i].1;
        }
        for (i, (_, _, title, tip)) in PAGES.iter().enumerate() {
            if self.over(&cell(pr, i, PAGES.len())) {
                self.tip(title, &[tip]);
            }
        }
        y + h + self.u(8.0)
    }

    /// Use for Auto-Loot: the profile open becomes Auto-Loot's; lit while it is.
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
        self.s.texts.push(label.to_owned());
        if let Some(why) = &data.refused {
            let (r, _) = self.key_at(
                "use",
                x,
                y,
                label,
                Look::Off("Auto-Loot is against this server's rules."),
                "",
            );
            if self.over(&r) {
                self.ui.clear_tip();
                self.tip(label, &[why.as_str()]);
            }
            return;
        }
        let Some(file) = file else {
            let _ = self.key_at("use", x, y, label, Look::Off(NOTHING_OPEN), "");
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
        let (_, click) = self.key_at("use", x, y, label, look, tip);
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

    /// The bar at the foot: a question, a name box, or the page's keys and the last sentence.
    pub(super) fn footer(&mut self, bar: Rect, data: &Data) {
        let _ = data;
        let h = self.u(KEY_H);
        let y = (bar.y + (bar.h - h) / 2.0 + self.u(2.0)).round();
        let x0 = bar.x;
        let line = self.t().line;
        flat::hairline(&mut self.ui, bar.x, bar.y, bar.w, line);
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
            let (r, click) = self.key_at(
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
            x = r.right() + self.u(4.0);
            let (r, click) = self.key_at(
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
        let colour = if self.s.said_bad { RED } else { self.t().dim };
        let said = self.s.said.clone();
        self.text(
            Rect::new(x, y, bar.right() - x, h),
            Face::Narrow10,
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
        let mut x = bar.right();
        let mut keys = vec![("confirm no", "Cancel", Look::Plain)];
        if no_reload {
            keys.push(("confirm reload", "Reload", Look::Plain));
        }
        keys.push(("confirm yes", yes, Look::Danger));
        let mut clicked = None;
        for (name, label, look) in keys {
            let w = self.key_w(label);
            x -= w;
            self.s.texts.push(label.to_owned());
            if self.key(name, Rect::new(x, y, w, self.u(KEY_H)), label, look) {
                clicked = Some(name);
            }
            x -= self.u(4.0);
        }
        let accent = self.t().accent;
        self.text(
            Rect::new(x0, y, x - x0 - self.u(6.0), self.u(KEY_H)),
            Face::Narrow11,
            accent,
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
        let h = self.u(KEY_H);
        let label = n.label();
        let dim = self.t().dim;
        let lw = flat::label(&mut self.ui, x0, y, h, label, dim) + self.u(10.0);
        self.s.texts.push(label.to_owned());
        let cancel_w = self.key_w("Cancel");
        let go_w = self.key_w(n.button());
        let cancel = Rect::new(bar.right() - cancel_w, y, cancel_w, h);
        let go = Rect::new(cancel.x - self.u(4.0) - go_w, y, go_w, h);
        let br = Rect::new(
            x0 + lw,
            y,
            (go.x - self.u(8.0) - x0 - lw).min(self.u(360.0)),
            h,
        );
        // The name offered stays all selected until the player types or clicks, so typing
        // replaces it.
        if self.s.name_fresh {
            if self.ui.ctx.input.down[0] {
                self.s.name_fresh = false;
            } else {
                let len = self.s.name_typed.chars().count();
                self.ui.ctx.input.edit.anchor = 0;
                self.ui.ctx.input.edit.caret = len;
            }
        }
        let before = self.s.name_typed.clone();
        let entered = flat::entry(
            &mut self.ui,
            "name box",
            br,
            &mut self.s.name_typed,
            &mut self.s.focus,
            NAME_BOX,
            Entry::default(),
        );
        if self.s.name_typed != before {
            self.s.name_fresh = false;
        }
        let typed = self.s.name_typed.trim().to_owned();
        let look = if typed.is_empty() {
            Look::Off("Type a name first.")
        } else {
            Look::Plain
        };
        let go_click = self.key("name go", go, n.button(), look);
        if self.key("name cancel", cancel, "Cancel", Look::Plain) {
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
        let dim = self.t().dim;
        let Some(doc) = self.s.doc.clone() else {
            let words = if self.s.waiting {
                "Reading the profile..."
            } else {
                "Choose a profile above, or make one with File, New."
            };
            self.text(area, Face::Narrow11, dim, Align::Centre, words);
            return;
        };
        let row = self.u(ROW);
        let shown = model::shown_rules(&doc, &self.s.search, self.s.filter);
        let filtered = shown.len() != doc.rules.len();
        // The columns.
        let cols = Cols::new(self, area.x, area.w);
        let head = Rect::new(area.x, area.y, area.w, self.u(20.0));
        let (at_x, action_x) = (cols.at.0 + self.u(4.0), cols.action.0 + self.u(6.0));
        // The requirements' head in full where its column has room for it.
        let caps = self.ui.style(Face::NarrowBold11, self.t().dim, 0.18);
        let words_head = if self.ui.measure(&caps, "REQUIREMENTS (ALL MUST MATCH)") <= cols.words.1
        {
            "Requirements (all must match)"
        } else {
            "Requirements"
        };
        flat::table_head(
            &mut self.ui,
            head,
            &[
                ("On", cols.on.0),
                ("#", at_x),
                ("Action", action_x),
                ("Name", cols.name.0),
                (words_head, cols.words.0),
                ("Items", cols.items.0),
            ],
        );
        let list = Rect::new(
            area.x,
            head.bottom() + self.u(2.0),
            area.w,
            area.bottom() - head.bottom() - self.u(2.0),
        );
        if doc.rules.is_empty() {
            self.text(
                list,
                Face::Narrow11,
                dim,
                Align::Centre,
                "Click + Add rule to start. The macro skips items that do not match any rule.",
            );
            return;
        }
        if shown.is_empty() {
            self.text(
                list,
                Face::Narrow11,
                dim,
                Align::Centre,
                "No rule matches the search.",
            );
            return;
        }
        let mut offset = self.s.list_scroll;
        flat::scroll(
            &mut self.ui,
            "rules scroll",
            list,
            f(shown.len()) * row,
            &mut offset,
        );
        self.s.list_scroll = offset;
        let first = first_row(offset, row);
        let counts = self.counts(doc.rules.len());
        for (n, at) in shown
            .iter()
            .skip(first)
            .take(rows_in(list.h, row))
            .enumerate()
        {
            let r = Rect::new(
                area.x,
                list.y + row * f(n),
                area.w - self.u(flat::SCROLL_W),
                row,
            );
            let mark = RowMark {
                selected: self.s.selected == Some(*at),
                active: false,
            };
            flat::table_row(&mut self.ui, r, first + n, mark);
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
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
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
        let t = self.t();
        let side = self.u(SIDE);
        let k = |c: (f32, f32)| Rect::new(c.0, r.y + (r.h - side) / 2.0, c.1, side);
        let on = rule.enabled();
        if let Some(now) = self.check(&format!("on {at}"), k(cols.on), "", on) {
            if let Some(d) = self.doc() {
                d.rules[at].set_enabled(now);
            }
        }
        if self.over(&k(cols.on)) {
            self.tip(
                "On",
                &["Off, the rule never matches; it stays in the file, as VTank switches it off."],
            );
        }
        // Its place, typed to move it.
        let place = (at + 1).to_string();
        let entry = Entry {
            numeric: true,
            align: Align::Centre,
            hint: "",
            max: 256,
            unit: "",
            clear: false,
            secret: false,
        };
        if let Some(typed) = self.typed(
            &format!("at {at}"),
            &format!("at {at}"),
            k(cols.at),
            &place,
            entry,
        ) {
            match typed.trim().parse::<usize>() {
                Ok(_) if filtered => {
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
        if self.over(&k(cols.at)) {
            self.tip("Place", &["Type a number to move the rule there. The first rule an item meets decides it."]);
        }
        let action = rule.action_name();
        self.s.texts.push(action.clone());
        if self.choice(&format!("action {at}"), k(cols.action), &action) {
            self.open_popup(Pop::Action(at), k(cols.action));
        }
        let nr = Rect::new(cols.name.0, r.y, cols.name.1, r.h);
        let wr = Rect::new(cols.words.0, r.y, cols.words.1, r.h);
        let over_n = self.ui.hit(&format!("rule {at}"), nr, true);
        let over_w = self.ui.hit(&format!("words {at}"), wr, true);
        let name_colour = if over_n.over || over_w.over {
            t.accent
        } else if on {
            t.text
        } else {
            t.faint
        };
        self.text(nr, Face::Narrow11, name_colour, Align::Left, &rule.name);
        self.text(wr, Face::Narrow10, t.dim, Align::Left, &rule.words());
        if over_n.click || over_w.click {
            self.s.selected = Some(at);
            self.s.page = Page::Rule(at);
            self.s.rule_scroll = 0.0;
            return true;
        }
        let ir = Rect::new(cols.items.0, r.y, cols.items.1, r.h);
        let (count, colour) = if items.is_empty() {
            ("-".to_owned(), t.faint)
        } else {
            (items.len().to_string(), t.text)
        };
        self.text(ir, Face::Dash10, colour, Align::Centre, &count);
        if !items.is_empty() && self.over(&ir) {
            let lines: Vec<&str> = items.iter().take(12).map(String::as_str).collect();
            self.tip("This rule decides these items now", &lines);
        }
        // Up, down, copy, remove.
        let step = side + self.u(2.0);
        let key = |i: f32| Rect::new(cols.keys + step * i, r.y + (r.h - side) / 2.0, side, side);
        let still = |why: &'static str, can: bool| {
            if can {
                Look::Plain
            } else {
                Look::Off(why)
            }
        };
        let up = if filtered {
            Look::Off(REORDER_FILTERED)
        } else {
            still("It is the first rule.", at > 0)
        };
        if self.icon_key(&format!("up {at}"), key(0.0), Glyph::CaretUp, up, "Move up") {
            if let Some(d) = self.doc() {
                self.s.selected = d.move_rule(at, at - 1);
            }
            return true;
        }
        let down = if filtered {
            Look::Off(REORDER_FILTERED)
        } else {
            still("It is the last rule.", at + 1 < n)
        };
        if self.icon_key(
            &format!("down {at}"),
            key(1.0),
            Glyph::CaretDown,
            down,
            "Move down",
        ) {
            if let Some(d) = self.doc() {
                self.s.selected = d.move_rule(at, at + 1);
            }
            return true;
        }
        if self.icon_key(
            &format!("copy {at}"),
            key(2.0),
            Glyph::Copy,
            Look::Plain,
            "Duplicate\nCopies the rule below it.",
        ) {
            if let Some(d) = self.doc() {
                self.s.selected = d.duplicate(at);
            }
            self.s.say("Rule copied below it.");
            return true;
        }
        if self.icon_key(
            &format!("remove {at}"),
            key(3.0),
            Glyph::Trash,
            Look::Danger,
            "Remove\nRemoves the rule. Nothing is written until Save.",
        ) {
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
        let t = self.t();
        let x0 = area.x;
        let right = area.right();
        let h = self.u(KEY_H);
        let gap = self.u(4.0);
        let mut y = area.y;
        // The header: back, which rule, and the keys that act on it.
        let back = Rect::new(x0, y, self.u(SIDE), h);
        if self.icon_key(
            "back",
            back,
            Glyph::ArrowLeft,
            Look::Plain,
            "Rules\nBack to the list.",
        ) {
            self.s.page = Page::Rules;
            return;
        }
        let title = format!("Rule {} of {n}", i + 1);
        self.s.texts.push(title.clone());
        let title_x = back.right() + self.u(10.0);
        let tw = flat::label(&mut self.ui, title_x, y, h, &title, t.accent);
        let mut x = back.right() + self.u(10.0) + tw + self.u(12.0);
        let prev = if i > 0 {
            Look::Plain
        } else {
            Look::Off("It is the first rule.")
        };
        let (r, click) = self.key_at("previous", x, y, "Previous", prev, "");
        if click {
            self.s.page = Page::Rule(i - 1);
            self.s.selected = Some(i - 1);
            return;
        }
        x = r.right() + gap;
        let next = if i + 1 < n {
            Look::Plain
        } else {
            Look::Off("It is the last rule.")
        };
        let (_, click) = self.key_at("next", x, y, "Next", next, "");
        if click {
            self.s.page = Page::Rule(i + 1);
            self.s.selected = Some(i + 1);
            return;
        }
        // Remove, Duplicate and Revert against the right.
        let mut x = right;
        x -= self.key_w("Remove");
        let (_, click) = self.key_at(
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
        x -= gap + self.key_w("Duplicate");
        let (_, click) = self.key_at(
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
        let was = self.s.rule_was.as_ref().map(|(_, r)| r.clone());
        let revert = if was.as_ref() == Some(&rule) {
            Look::Off("Nothing has changed since this page opened.")
        } else {
            Look::Plain
        };
        x -= gap + self.key_w("Revert");
        let (_, click) = self.key_at(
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
        y += h + self.u(10.0);
        // Name, action, Keep #, on.
        let lw = flat::label(&mut self.ui, x0, y, h, "Name", t.dim) + self.u(8.0);
        let nr = Rect::new(x0 + lw, y, self.u(260.0), h);
        if let Some(typed) = self.typed(
            "rule name",
            &format!("name {i}"),
            nr,
            &rule.name,
            Entry::default(),
        ) {
            if let Some(d) = self.doc() {
                d.rules[i].name = typed.trim().to_owned();
            }
        }
        let mut x = nr.right() + self.u(16.0);
        x += flat::label(&mut self.ui, x, y, h, "Action", t.dim) + self.u(8.0);
        let ar = Rect::new(x, y, self.u(120.0), h);
        let label = model::action_name(rule.action, None);
        if self.choice("rule action", ar, &label) {
            self.open_popup(Pop::Action(i), ar);
        }
        x = ar.right() + self.u(16.0);
        if rule.action == KEEP_UP_TO {
            x += flat::label(&mut self.ui, x, y, h, "Keep up to", t.dim) + self.u(8.0);
            let count = rule.keep_count.unwrap_or(1);
            let kr = Rect::new(x, y, self.u(110.0), h);
            if let Some(v) = self.number("keep count", kr, count, 0) {
                if let Some(d) = self.doc() {
                    d.rules[i].keep_count = Some(v);
                }
            }
            if self.over(&kr) {
                let tip = if rule.per_day.is_some() {
                    "Loots the item until this many were picked up in the window."
                } else {
                    "Loots the item until you carry this many."
                };
                self.tip("Keep up to", &[tip]);
            }
            x = kr.right() + self.u(16.0);
            // Keep # per day, RynthAi's: the count is of pickups in a window, not of the pack.
            let pr = Rect::new(x, y, self.u(90.0), h);
            if let Some(on) = self.check("rule per day", pr, "Per Day", rule.per_day.is_some()) {
                if let Some(d) = self.doc() {
                    d.rules[i].per_day = on.then_some(24);
                }
            }
            if self.over(&pr) {
                self.tip(
                    "Per Day",
                    &[
                        "Counts what this character picked up in the window, not what the pack holds,",
                        "for items that get used or sold, such as treasure maps. Each pickup frees its",
                        "place the window's hours after it was made. /ra loot today shows the counts.",
                    ],
                );
            }
            x = pr.right() + self.u(8.0);
            if let Some(hours) = rule.per_day {
                let hr = Rect::new(x, y, self.u(90.0), h);
                if let Some(v) = self.number("per day hours", hr, i64::from(hours), 1) {
                    if let Some(d) = self.doc() {
                        d.rules[i].per_day = Some(u32::try_from(v.clamp(1, 168)).unwrap_or(24));
                    }
                }
                if self.over(&hr) {
                    self.tip("Hours", &["The window, from 1 to 168 hours. 24 is a day."]);
                }
                x = hr.right() + self.u(16.0);
            }
        }
        let cr = Rect::new(x, y, self.u(60.0), h);
        if let Some(on) = self.check("rule on", cr, "On", rule.enabled()) {
            if let Some(d) = self.doc() {
                d.rules[i].set_enabled(on);
            }
        }
        y += h + self.u(8.0);
        if let Some(e) = rule.expr.as_deref().filter(|e| !e.trim().is_empty()) {
            let line = format!("Custom expression: {e}");
            let r = Rect::new(x0, y, right - x0, self.u(16.0));
            self.text(r, Face::Narrow10, t.faint, Align::Left, &line);
            if self.over(&r) {
                self.tip(
                    "Custom expression",
                    &["VTank and Pyreal don't use it. It is kept as it is."],
                );
            }
            y += self.u(18.0);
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
                "Select an item, or click one on the Items page, to try it requirement by requirement."
                    .to_owned()
            }
        };
        self.text(
            Rect::new(x0, y, right - x0, self.u(16.0)),
            Face::Narrow10,
            t.dim,
            Align::Left,
            &tried,
        );
        y += self.u(24.0);
        y = flat::section(
            &mut self.ui,
            x0,
            y,
            right - x0,
            "Requirements (all must match)",
        );
        // The requirements.
        let listed: Vec<usize> = rule.listed().map(|(j, _)| j).collect();
        let row = self.u(FORM_ROW);
        let foot = h + self.u(8.0) + self.u(2.0 * 15.0) + self.u(4.0);
        let list = Rect::new(x0, y, right - x0, (area.bottom() - y - foot).max(row));
        let mut offset = self.s.rule_scroll;
        flat::scroll(
            &mut self.ui,
            "requirements scroll",
            list,
            f(listed.len()) * row,
            &mut offset,
        );
        self.s.rule_scroll = offset;
        let first = first_row(offset, row);
        if listed.is_empty() {
            self.text(
                list,
                Face::Narrow11,
                t.dim,
                Align::Centre,
                "No requirements: this rule matches every item.",
            );
        }
        let marks: Option<Vec<Option<bool>>> = focus
            .as_ref()
            .filter(|fc| Some(fc.id) == self.focus(data))
            .and_then(|fc| fc.reqs.get(i).cloned());
        for (n, j) in listed
            .iter()
            .skip(first)
            .take(rows_in(list.h, row))
            .enumerate()
        {
            let r = Rect::new(
                x0,
                list.y + row * f(n),
                list.w - self.u(flat::SCROLL_W),
                row,
            );
            flat::table_row(&mut self.ui, r, first + n, RowMark::default());
            let mark = marks.as_ref().and_then(|m| m.get(*j).copied());
            if self.req_row(r, i, *j, &rule, mark) {
                break;
            }
        }
        // Add, and the rule in words.
        let ay = list.bottom() + self.u(8.0);
        let (r, click) = self.key_at(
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
        let style = self.ui.style(Face::Narrow10, t.dim, 0.0);
        let mut wy = r.bottom() + self.u(4.0);
        let lh = self.u(15.0);
        for l in self
            .ui
            .p
            .wrap(&style, &words, right - x0)
            .into_iter()
            .take(2)
        {
            self.ui.text(style, x0, wy, lh, &l);
            wy += lh;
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
        let t = self.t();
        let h = self.u(KEY_H);
        let y = r.y + (r.h - h) / 2.0;
        let mut x = r.x + self.u(6.0);
        let never = model::never_matches(q.ty);
        let tw = self.u(180.0);
        let type_colour = if never.is_some() { t.faint } else { t.text };
        self.text(
            Rect::new(x, y, tw, h),
            Face::Narrow11,
            type_colour,
            Align::Left,
            &model::type_name(q.ty),
        );
        x += tw + self.u(6.0);
        let side = self.u(SIDE);
        let keys = side * 3.0 + self.u(4.0) + self.u(6.0);
        let mark_w = self.u(96.0);
        let fields_right = r.right() - keys - mark_w - self.u(8.0);
        match model::fields(q.ty) {
            Some(fields) => {
                for (k, (label, kind)) in fields.iter().enumerate() {
                    let lw = self.measure(Face::Narrow10, label) + self.u(6.0);
                    self.text(
                        Rect::new(x, y, lw, h),
                        Face::Narrow10,
                        t.dim,
                        Align::Left,
                        label,
                    );
                    x += lw;
                    let w = match kind {
                        Kind::Pattern => self.u(170.0),
                        Kind::Whole | Kind::Number | Kind::YesNo => self.u(80.0),
                        _ => self.u(150.0),
                    }
                    .min((fields_right - x).max(self.u(40.0)));
                    let br = Rect::new(x, y, w, h);
                    self.line_box(br, i, j, k, *kind, q);
                    x += w + self.u(10.0);
                }
            }
            None => {
                let raw = q.lines.join(" | ");
                let rr = Rect::new(x, y, (fields_right - x).max(self.u(40.0)), h);
                self.text(
                    rr,
                    Face::Narrow10,
                    t.faint,
                    Align::Left,
                    &format!("Kept as it is: {raw}"),
                );
                self.ui.note(&format!("kept {j}"), rr);
            }
        }
        if let Some(why) = never {
            let rr = Rect::new(r.x, y, tw, h);
            if self.over(&rr) {
                self.tip(&model::type_name(q.ty), &[why]);
            }
        }
        // What the item tried makes of it.
        let mr = Rect::new(r.right() - keys - mark_w, y, mark_w, h);
        let (words, colour) = match mark {
            Some(Some(true)) => ("Met", t.accent),
            Some(Some(false)) => ("Not met", RED),
            Some(None) => ("Needs appraisal", t.accent),
            None => ("", t.dim),
        };
        self.text(mr, Face::Narrow10, colour, Align::Centre, words);
        // Up, down, remove.
        let listed: Vec<usize> = rule.listed().map(|(n, _)| n).collect();
        let place = listed.iter().position(|n| *n == j).unwrap_or(0);
        let step = side + self.u(2.0);
        let x1 = r.right() - keys + self.u(6.0);
        let key = |n: f32| Rect::new(x1 + step * n, y, side, h);
        let up = if place > 0 {
            Look::Plain
        } else {
            Look::Off("It is the first requirement.")
        };
        if self.icon_key(
            &format!("req up {j}"),
            key(0.0),
            Glyph::CaretUp,
            up,
            "Move up",
        ) {
            let other = listed[place - 1];
            if let Some(d) = self.doc() {
                d.rules[i].reqs.swap(j, other);
            }
            return true;
        }
        let down = if place + 1 < listed.len() {
            Look::Plain
        } else {
            Look::Off("It is the last requirement.")
        };
        if self.icon_key(
            &format!("req down {j}"),
            key(1.0),
            Glyph::CaretDown,
            down,
            "Move down",
        ) {
            let other = listed[place + 1];
            if let Some(d) = self.doc() {
                d.rules[i].reqs.swap(j, other);
            }
            return true;
        }
        if self.icon_key(
            &format!("req remove {j}"),
            key(2.0),
            Glyph::Trash,
            Look::Danger,
            "Remove\nRemoves the requirement. Nothing is written until Save.",
        ) {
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
            self.s.texts.push(shown.clone());
            if self.choice(&name, br, &shown) {
                self.open_popup(Pop::Line(i, j, k, kind), br);
            }
            return;
        }
        let entry = if kind == Kind::Pattern {
            Entry::default()
        } else {
            NUMBER
        };
        if let Some(typed) = self.typed(&name, &format!("line {i} {j} {k}"), br, &shown, entry) {
            match model::typed(kind, &typed) {
                Ok(v) => self.set_line(i, j, k, v),
                Err(why) => self.s.say_bad(why),
            }
        }
        if kind == Kind::Pattern && self.over(&br) {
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

    // ---- The Items page ----

    #[allow(clippy::too_many_lines)]
    pub(super) fn items_page(&mut self, area: Rect, data: &Data) {
        let t = self.t();
        let x0 = area.x;
        let w = area.w;
        let mut y = area.y;
        if self.s.doc.is_none() {
            self.text(
                area,
                Face::Narrow11,
                t.dim,
                Align::Centre,
                "Open a profile to try it on your items.",
            );
            return;
        }
        let Some(tested) = self.s.tested.clone() else {
            self.text(
                area,
                Face::Narrow11,
                t.dim,
                Align::Centre,
                "Trying the profile on your items...",
            );
            return;
        };
        if let Some(e) = &tested.error {
            self.text(
                Rect::new(x0, y, w, self.u(20.0)),
                Face::Narrow11,
                RED,
                Align::Left,
                e,
            );
            return;
        }
        let rules = self
            .s
            .doc
            .as_ref()
            .map(|d| d.rules.clone())
            .unwrap_or_default();
        let mut tally: Vec<(String, usize)> = Vec::new();
        for it in &tested.items {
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
        let summary = if tested.items.is_empty() {
            "No items in your packs or the open corpse or chest.".to_owned()
        } else {
            tally
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(" | ")
        };
        self.text(
            Rect::new(x0, y, w, self.u(18.0)),
            Face::Narrow11,
            t.text,
            Align::Left,
            &summary,
        );
        y += self.u(18.0);
        let hint = "The profile as edited, unsaved, on what you carry and the open corpse or chest. Click an item to see why.";
        self.text(
            Rect::new(x0, y, w, self.u(16.0)),
            Face::Narrow10,
            t.dim,
            Align::Left,
            hint,
        );
        y += self.u(22.0);
        if let Some((id, name)) = data.target.clone() {
            let h = self.u(KEY_H);
            let label = "Try the selected item";
            let kw = self.key_w(label);
            let line = format!("Selected: {name}. A rule's page tries it.");
            let r = Rect::new(x0, y, w - kw - self.u(10.0), h);
            self.text(r, Face::Narrow10, t.accent, Align::Left, &line);
            let (_, click) = self.key_at(
                "try selected",
                x0 + w - kw,
                y,
                label,
                Look::Plain,
                "Tries the item selected in the world or a pack.",
            );
            if click {
                self.s.focus_item = Some(id);
                self.open_deciding(&tested, id);
            }
            y += h + self.u(8.0);
        }
        let row = self.u(ITEM);
        let room = w - self.u(flat::SCROLL_W);
        let nw = room * 0.36;
        let pw = room * 0.22;
        let pad = self.u(8.0);
        let head = Rect::new(x0, y, w, self.u(20.0));
        flat::table_head(
            &mut self.ui,
            head,
            &[
                ("Item", x0 + pad),
                ("Where", x0 + pad + nw),
                ("Profile actions", x0 + pad + nw + pw),
            ],
        );
        y = head.bottom() + self.u(2.0);
        let list = Rect::new(area.x, y, area.w, area.bottom() - y);
        let mut offset = self.s.items_scroll;
        flat::scroll(
            &mut self.ui,
            "items scroll",
            list,
            f(tested.items.len()) * row,
            &mut offset,
        );
        self.s.items_scroll = offset;
        let first = first_row(offset, row);
        for (n, it) in tested
            .items
            .iter()
            .skip(first)
            .take(rows_in(list.h, row))
            .enumerate()
        {
            let r = Rect::new(x0, list.y + row * f(n), room, row);
            let mark = RowMark {
                selected: self.s.focus_item == Some(it.id),
                active: false,
            };
            flat::table_row(&mut self.ui, r, first + n, mark);
            let hit = self.ui.hit(&format!("item {}", it.id), r, true);
            let name_colour = if hit.over { t.accent } else { t.text };
            let cx = r.x + pad;
            self.text(
                Rect::new(cx, r.y, nw - self.u(6.0), r.h),
                Face::Narrow11,
                name_colour,
                Align::Left,
                &it.name,
            );
            self.text(
                Rect::new(cx + nw, r.y, pw - self.u(6.0), r.h),
                Face::Narrow10,
                t.dim,
                Align::Left,
                &it.place,
            );
            let (verdict, colour) = match it.verdict {
                Verdict::Rule(i) => (
                    rules.get(i).map_or_else(String::new, |r| {
                        format!("{}: rule {}, {}", r.action_name(), i + 1, r.name)
                    }),
                    rules.get(i).map_or(t.text, |r| action_colour(r.action, &t)),
                ),
                Verdict::Appraise => ("Needs an appraisal first".to_owned(), t.accent),
                Verdict::Nothing => ("Not looted: no rule matches".to_owned(), t.faint),
            };
            self.text(
                Rect::new(cx + nw + pw, r.y, r.right() - cx - nw - pw, r.h),
                Face::Narrow11,
                colour,
                Align::Left,
                &verdict,
            );
            if hit.click {
                self.s.focus_item = Some(it.id);
                self.open_deciding(&tested, it.id);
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
        let input = &mut *self.ui.ctx.input;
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
            let input = &mut *self.ui.ctx.input;
            input.pressed = c.pressed;
            input.mouse = c.mouse;
            input.wheel = c.wheel;
            self.ui.clear_tip();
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
                items.push(Item {
                    tip: Some(LOOT_FOLDER),
                    ..Item::new("folder", "Open Loot Folder", false)
                });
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
                "folder" => self.s.folder_asked = true,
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
        let pad = self.u(5.0);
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
            .map(|i| self.measure(Face::Narrow11, &i.label))
            .fold(0.0_f32, f32::max);
        let w = (widest + self.u(36.0))
            .max(anchor.w)
            .max(self.u(180.0))
            .min(self.u(380.0));
        let head = if filtering { line + pad } else { 0.0 };
        let hgt = f(lines) * line + 2.0 * pad + head;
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
        self.ui.ctx.over_quiet(&r);
        flat::popup(&mut self.ui, r);
        let mut chosen = None;
        if filtering {
            let fr = Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, line);
            if self.s.focus == 0 {
                self.s.focus = FILTER_BOX;
            }
            let entry = Entry::filter(if numbers {
                "Type to filter, or a number"
            } else {
                "Type to filter"
            });
            let entered = flat::entry(
                &mut self.ui,
                "list filter",
                fr,
                &mut self.s.popup_filter,
                &mut self.s.focus,
                FILTER_BOX,
                entry,
            );
            if entered {
                if let Some(first) = shown.first() {
                    chosen = Some(first.key.clone());
                }
            }
        }
        let area = Rect::new(
            r.x + pad,
            r.y + pad + head,
            r.w - 2.0 * pad,
            f(lines) * line,
        );
        let mut offset = self.s.popup_scroll;
        flat::scroll(
            &mut self.ui,
            "list scroll",
            area,
            f(shown.len()) * line,
            &mut offset,
        );
        self.s.popup_scroll = offset;
        let first = first_row(offset, line);
        let narrow = if shown.len() > ITEMS {
            self.u(flat::SCROLL_W + 2.0)
        } else {
            0.0
        };
        for (n, item) in shown.iter().skip(first).take(ITEMS).enumerate() {
            let ir = Rect::new(area.x, area.y + line * f(n), area.w - narrow, line);
            let look = item.not.map_or(Look::Plain, Look::Off);
            self.s.texts.push(item.label.clone());
            if flat::menu_row(
                &mut self.ui,
                &format!("pick {}", item.label),
                ir,
                &item.label,
                item.on,
                look,
            ) {
                chosen = Some(item.key.clone());
            }
            if let Some(tip) = item.tip.filter(|_| self.over(&ir)) {
                self.tip(&item.label, &[tip]);
            }
        }
        chosen
    }
}

/// Cell `i` of `n` of a strip across `r`, as the kit's segments cut it.
fn cell(r: Rect, i: usize, n: usize) -> Rect {
    let w = r.w / f(n);
    let x = (r.x + w * f(i)).round();
    Rect::new(x, r.y, (r.x + w * f(i + 1)).round() - x, r.h)
}

/// The columns of the rules list: each one's left and width, and where the row keys start.
struct Cols {
    on: (f32, f32),
    at: (f32, f32),
    action: (f32, f32),
    name: (f32, f32),
    words: (f32, f32),
    items: (f32, f32),
    keys: f32,
}

impl Cols {
    fn new(pen: &Pen<'_, '_, '_>, x: f32, w: f32) -> Self {
        let u = |v: f32| pen.u(v);
        let on = (x + u(8.0), u(SIDE));
        let at = (on.0 + on.1 + u(6.0), u(34.0));
        let action = (at.0 + at.1 + u(6.0), u(96.0));
        let name = (action.0 + action.1 + u(10.0), u(190.0));
        let keys = x + w - u(flat::SCROLL_W) - u(6.0) - u(SIDE) * 4.0 - u(6.0);
        let items = (keys - u(10.0) - u(40.0), u(40.0));
        let words = (
            name.0 + name.1 + u(8.0),
            (items.0 - name.0 - name.1 - u(16.0)).max(0.0),
        );
        Self {
            on,
            at,
            action,
            name,
            words,
            items,
            keys,
        }
    }
}

/// An action's colour in the lists: Keep and Keep # in the accent, Delete faint, the rest plain.
fn action_colour(code: i64, t: &Theme) -> u32 {
    match code {
        1 | KEEP_UP_TO => t.accent,
        0 => t.faint,
        _ => t.text,
    }
}
