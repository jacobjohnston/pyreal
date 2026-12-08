//! The Navigation window's parts: the status card, the file bar, the step list and the map, the
//! selected step's editor, the route tools and the add bar.

use pyreal_rynthai_panel::theme::Theme;

use super::pen::{Item, Look, Pen, RED, SMALL, TEXT};
use super::{
    Insert, Naming, NavAt, NavEnd, NavKind, NavNewStep, NavRequest, Pop, REACH, SPACING, TIDY,
};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;

/// RynthAi's recall spells, by id, in its order: what a recall step can cast.
pub const RECALLS: [u32; 33] = [
    48, 2645, 2647, 1635, 1636, 157, 158, 1637, 2648, 2649, 2650, 2931, 2023, 2041, 2358, 2813,
    2941, 2943, 3865, 3929, 3930, 4084, 4198, 4213, 4907, 4908, 4909, 5175, 5330, 5541, 6150, 6321,
    6322,
];

/// What a follow route's step controls say.
const FOLLOW: &str = "A follow route has no steps: it follows a player, which Follow does.";
/// What Go Here Next and the like say for a route Hunting a route does not follow.
const NOT_HUNTED: &str = "Save the route first: Hunting a route follows the saved route open here.";
const META: &str = "The meta chooses the route now: turn the meta off to steer it here.";
/// The list's line when nothing is said.
const HINT: &str =
    "Click a step to select it (Ctrl or Shift for more), double-click to walk to it next, right-click for more.";

/// A row of the step list, in layout units.
const ROW: f32 = 26.0;

/// The whole of `v` tenths as words: "5", "2.5".
#[must_use]
pub fn tenths_words(v: u32) -> String {
    if v.is_multiple_of(10) {
        format!("{}", v / 10)
    } else {
        format!("{}.{}", v / 10, v % 10)
    }
}

/// A number of metres or seconds typed, in tenths, within `range`; `None` when it isn't one.
#[must_use]
pub fn tenths_typed(text: &str, range: (u32, u32)) -> Option<u32> {
    let v: f32 = text
        .trim()
        .trim_end_matches(['m', 's'])
        .trim()
        .replace(',', ".")
        .parse()
        .ok()?;
    if !v.is_finite() || v < 0.0 {
        return None;
    }
    let t = u32::try_from(pyreal_primitives::num::to_i32((v * 10.0).round())).ok()?;
    Some(t.clamp(range.0, range.1))
}

/// A whole number typed, within `range`.
#[must_use]
pub fn whole_typed(text: &str, range: (u32, u32)) -> Option<u32> {
    let v: i64 = text
        .trim()
        .trim_end_matches(['%', '°'])
        .trim()
        .parse()
        .ok()?;
    let v = u32::try_from(v.max(0)).ok()?;
    Some(v.clamp(range.0, range.1))
}

impl Pen<'_, '_, '_> {
    /// A greyed button saying `why`.
    fn off(&mut self, name: &str, r: Rect, label: &str, why: &str) {
        let (over, _) = self.hit(name, r, false);
        let inner = Rect::new(r.x + self.u(4.0), r.y, r.w - self.u(8.0), r.h);
        self.fill(r, self.t.inset);
        self.rim(r, self.t.line);
        self.text(inner, TEXT, self.t.faint, Align::Centre, label);
        if over {
            self.tip(label, &[why]);
        }
    }

    /// A button, greyed with `why` when there is one.
    fn press(&mut self, name: &str, r: Rect, label: &str, look: Look, why: Option<&str>) -> bool {
        match why {
            Some(w) => {
                self.off(name, r, label, w);
                false
            }
            None => self.button(name, r, label, look),
        }
    }

    fn label(&mut self, r: Rect, text: &str) {
        self.text(r, TEXT, self.t.dim, Align::Right, text);
    }

    /// Rects `widths` wide, left to right from `x` along `row`, `gap` apart.
    fn lay(&self, row: Rect, widths: &[f32]) -> Vec<Rect> {
        let gap = self.u(6.0);
        let mut x = row.x;
        widths
            .iter()
            .map(|w| {
                let r = Rect::new(x, row.y, self.u(*w), row.h);
                x += self.u(*w) + gap;
                r
            })
            .collect()
    }

    /// Why a step control can't be used: a follow route has no steps.
    fn steps_why(&self) -> Option<&'static str> {
        (self.s.view.end == NavEnd::Follow).then_some(FOLLOW)
    }

    /// Why the hunt can't be steered from here.
    fn steer_why(&self) -> Option<&'static str> {
        if self.s.view.meta_says.is_some() {
            Some(META)
        } else if !self.s.view.hunts {
            Some(NOT_HUNTED)
        } else {
            None
        }
    }

    pub(super) fn body(&mut self, body: Rect) {
        let (pad, gap, row) = (self.u(8.0), self.u(6.0), self.u(28.0));
        let x0 = body.x + pad;
        let w = body.w - 2.0 * pad;
        let mut y = body.y + pad;
        self.status(Rect::new(x0, y, w, self.u(48.0)));
        y += self.u(48.0) + gap;
        self.file_bar(Rect::new(x0, y, w, row));
        y += row + gap;
        let bottom = body.bottom() - pad;
        let hint = Rect::new(x0, bottom - self.u(22.0), w, self.u(22.0));
        let add_h = row * 3.0 + gap * 2.0;
        let add = Rect::new(x0, hint.y - gap - add_h, w, add_h);
        let tools_h = row * 2.0 + gap;
        let tools = Rect::new(x0, add.y - gap - tools_h, w, tools_h);
        let main_h = (tools.y - gap - y).max(row * 3.0);
        let list_h = main_h - row - gap;
        let map_w = list_h.min(w * 0.36);
        let list = Rect::new(x0, y, w - map_w - gap, list_h);
        let map = Rect::new(list.right() + gap, y, map_w, map_w);
        self.list(list);
        self.map(map);
        self.selection(Rect::new(x0, list.bottom() + gap, w, row));
        self.tools(tools);
        self.add_bar(add);
        self.hint(hint);
    }

    /// RynthAi's status card: whether the route runs, what it is doing, and Start or Stop.
    fn status(&mut self, r: Rect) {
        let t = self.t;
        self.fill(r, t.inset);
        self.rim(r, t.line);
        let v = self.s.view.clone();
        let (chip, colour) = if v.recording.is_some() {
            ("RECORDING", RED)
        } else if v.running && v.hunts {
            ("RUNNING", self.t.accent)
        } else if v.running {
            ("HUNTING", self.t.accent)
        } else {
            ("STOPPED", t.dim)
        };
        let c = Rect::new(
            r.x + self.u(8.0),
            r.y + self.u(9.0),
            self.u(104.0),
            r.h - self.u(18.0),
        );
        self.fill(c, Theme::a(colour, 0.22));
        self.rim(c, colour);
        self.text(c, SMALL, colour, Align::Centre, chip);
        let total = v.points.len();
        let title = if let Some(n) = v.recording {
            match n {
                1 => "Recording: 1 step taken. Walk the route.".to_owned(),
                n => format!("Recording: {n} steps taken. Walk the route."),
            }
        } else if v.running && v.hunts {
            match v.next {
                Some(i) if !v.progress.is_empty() => {
                    format!("Walking to step {} of {total}. {}", i + 1, v.progress)
                }
                Some(i) => format!("Walking to step {} of {total}.", i + 1),
                None if !v.progress.is_empty() => v.progress.clone(),
                None => "Hunting a route: choosing the step to walk to.".to_owned(),
            }
        } else if v.running {
            v.meta_says
                .clone()
                .unwrap_or_else(|| "Hunting a route follows another route.".to_owned())
        } else {
            "Stopped.".to_owned()
        };
        let button_w = self.u(120.0);
        let words_x = c.right() + self.u(10.0);
        let words_w = r.right() - button_w - self.u(16.0) - words_x;
        let top = Rect::new(words_x, r.y + self.u(4.0), words_w, self.u(22.0));
        self.text(top, TEXT, t.text, Align::Left, &title);
        let end = match v.end {
            NavEnd::Once => "run once",
            NavEnd::Loop => "a loop",
            NavEnd::BackAndForth => "there and back",
            NavEnd::Follow => "a follow route",
        };
        let mut sub = format!(
            "{}{}: {} steps, {end}.",
            v.name,
            if v.dirty { " (not saved)" } else { "" },
            total
        );
        if let Some(m) = &v.meta_says {
            sub.push(' ');
            sub.push_str(m);
        }
        let under = Rect::new(words_x, r.y + self.u(24.0), words_w, self.u(20.0));
        self.text(under, SMALL, t.dim, Align::Left, &sub);
        let b = Rect::new(
            r.right() - button_w - self.u(8.0),
            r.y + self.u(8.0),
            button_w,
            r.h - self.u(16.0),
        );
        if v.running {
            if self.button("stop", b, "Stop", Look::Danger) {
                self.run = Some(false);
            }
            return;
        }
        let why = v.run_refused.clone().or_else(|| {
            if v.meta_says.is_some() {
                Some(META.to_owned())
            } else if v.end == NavEnd::Follow {
                Some(FOLLOW.to_owned())
            } else if v.points.is_empty() {
                Some("The route has no steps: add some, or record it.".to_owned())
            } else if !v.hunts {
                Some(NOT_HUNTED.to_owned())
            } else {
                None
            }
        });
        if self.press("start", b, "Start", Look::Lit, why.as_deref()) {
            self.run = Some(true);
        }
    }

    /// The route file's controls, or the name being typed, or the question before a delete.
    fn file_bar(&mut self, r: Rect) {
        let v = self.s.view.clone();
        if let Some(naming) = self.s.naming {
            let cells = self.lay(r, &[90.0, 300.0, 90.0, 320.0]);
            let (what, shown) = match naming {
                Naming::SaveAs => ("Save as", String::new()),
                Naming::Rename => ("Rename to", v.name.clone()),
            };
            self.label(cells[0], &format!("{what}:"));
            if let Some(text) = self.typed(
                "route name",
                "route name",
                cells[1],
                &shown,
                self.t.accent,
                Align::Left,
                None,
            ) {
                if !text.trim().is_empty() {
                    self.ask(match naming {
                        Naming::SaveAs => NavRequest::SaveAs(text.trim().to_owned()),
                        Naming::Rename => NavRequest::Rename(text.trim().to_owned()),
                    });
                    self.s.naming = None;
                }
            }
            if self.button("cancel name", cells[2], "Cancel", Look::Plain) {
                self.s.naming = None;
            }
            self.text(
                cells[3],
                SMALL,
                self.t.dim,
                Align::Left,
                "Click the box, type the name and press Enter.",
            );
            return;
        }
        if self.s.confirm_delete {
            let cells = self.lay(r, &[430.0, 120.0, 100.0]);
            let file = v.file.clone().unwrap_or_default();
            self.text(
                cells[0],
                TEXT,
                RED,
                Align::Left,
                &format!("Delete the route file {}? It can't be undone.", v.name),
            );
            if self.button("delete yes", cells[1], "Delete it", Look::Danger) {
                self.ask(NavRequest::Delete(file));
                self.s.confirm_delete = false;
            }
            if self.button("delete no", cells[2], "Keep it", Look::Plain) {
                self.s.confirm_delete = false;
            }
            return;
        }
        let cells = self.lay(r, &[50.0, 260.0, 64.0, 64.0, 84.0, 84.0, 74.0]);
        self.label(cells[0], "Route");
        let shown = if v.dirty {
            format!("{} *", v.name)
        } else {
            v.name.clone()
        };
        if self.choice("routes", cells[1], &shown, self.t.accent, true) {
            self.open(Pop::Routes, cells[1]);
        }
        if self.ctx.over_quiet(&cells[1]) && v.dirty {
            self.tip(
                "Routes",
                &["Opening another route drops the changes not saved here."],
            );
        }
        if self.button_tip(
            "new",
            cells[2],
            "New",
            Look::Plain,
            "A new, empty route. Save it under a name for Hunting a route to follow it.",
        ) {
            self.ask(NavRequest::New);
        }
        let no_file = v
            .file
            .is_none()
            .then_some("A new route has no file yet: use Save as.");
        if self.press("save", cells[3], "Save", Look::Plain, no_file) {
            self.ask(NavRequest::Save);
        }
        if self.button("save as", cells[4], "Save as", Look::Plain) {
            self.s.naming = Some(Naming::SaveAs);
        }
        if self.press("rename", cells[5], "Rename", Look::Plain, no_file) {
            self.s.naming = Some(Naming::Rename);
        }
        if self.press("delete", cells[6], "Delete", Look::Danger, no_file) {
            self.s.confirm_delete = true;
        }
    }

    /// The steps, with the one walked to next and the ones selected.
    #[allow(clippy::too_many_lines)]
    fn list(&mut self, area: Rect) {
        let t = self.t;
        self.fill(area, t.inset | 0xFF00_0000);
        self.rim(area, t.line);
        let v = self.s.view.clone();
        if v.end == NavEnd::Follow {
            let who = v.follow_target.as_deref().unwrap_or("a player");
            let r = Rect::new(area.x, area.y + self.u(20.0), area.w, self.u(24.0));
            self.text(
                r,
                TEXT,
                t.dim,
                Align::Centre,
                &format!("A follow route: it follows {who}. Follow walks it; Hunting a route has no steps here."),
            );
            return;
        }
        let head = Rect::new(area.x, area.y, area.w, self.u(22.0));
        self.fill(head, Theme::a(t.text, 0.05));
        let num_w = self.u(52.0);
        let buttons_w = self.u(3.0 * 22.0 + 2.0 * 3.0);
        let label_w = (area.w - num_w - buttons_w - self.u(28.0)) * 0.42;
        let pad = self.u(6.0);
        self.text(
            Rect::new(area.x + pad, head.y, num_w - pad, head.h),
            SMALL,
            t.dim,
            Align::Left,
            "#",
        );
        self.text(
            Rect::new(area.x + num_w, head.y, label_w, head.h),
            SMALL,
            t.dim,
            Align::Left,
            "Step",
        );
        self.text(
            Rect::new(
                area.x + num_w + label_w,
                head.y,
                area.w - num_w - label_w,
                head.h,
            ),
            SMALL,
            t.dim,
            Align::Left,
            "Where, or what it does",
        );
        let row = self.u(ROW);
        let top = head.bottom();
        let fit = ((area.bottom() - top) / row).floor().max(1.0);
        let list = Rect::new(area.x, top, area.w, fit * row);
        if v.points.is_empty() {
            let r = Rect::new(area.x, top + self.u(16.0), area.w, row);
            self.text(
                r,
                TEXT,
                t.dim,
                Align::Centre,
                "No steps yet: add a waypoint where you stand, or press Record and walk.",
            );
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        // LINT-OK: a route's steps.
        let content = v.points.len() as f32 * row;
        // The step walked to next comes into sight when it changes.
        if v.next != self.s.followed_next {
            self.s.followed_next = v.next;
            if let Some(i) = v.next {
                #[allow(clippy::cast_precision_loss)]
                // LINT-OK: a route's steps.
                let at = i as f32 * row;
                if at < self.s.list_scroll || at + row > self.s.list_scroll + list.h {
                    self.s.list_scroll = (at - row).max(0.0);
                }
            }
        }
        let mut offset = self.s.list_scroll;
        kit::scroll(self.p, self.ctx, list, content, &mut offset);
        self.s.list_scroll = offset;
        let first =
            usize::try_from(pyreal_primitives::num::to_i32((offset / row).floor())).unwrap_or(0);
        let count = usize::try_from(pyreal_primitives::num::to_i32(fit)).unwrap_or(1);
        let ids: Vec<u64> = v.points.iter().map(|p| p.id).collect();
        let scroll_room = self.u(14.0);
        for (n, pt) in v.points.iter().enumerate().skip(first).take(count) {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: the rows on screen.
            let ry = top + row * (n - first) as f32;
            let r = Rect::new(area.x, ry, area.w - scroll_room, row);
            let selected = self.s.selected.contains(&pt.id);
            let next = v.next == Some(n) && v.hunts;
            if selected {
                self.fill(r, Theme::a(t.accent, 0.22));
            } else if next {
                self.fill(r, Theme::a(self.t.accent, 0.14));
            } else if n % 2 == 1 {
                self.fill(r, Theme::a(t.text, 0.04));
            }
            // The row's own buttons take their press before the row does.
            let bw = self.u(22.0);
            let bx = r.right() - buttons_w;
            let up = Rect::new(bx, r.y + self.u(3.0), bw, r.h - self.u(6.0));
            let down = Rect::new(up.right() + self.u(3.0), up.y, bw, up.h);
            let cross = Rect::new(down.right() + self.u(3.0), up.y, bw, up.h);
            if self.arrow(&format!("up {}", n + 1), up, true, n > 0) {
                self.ask(NavRequest::Move(vec![pt.id], -1));
            }
            if self.arrow(
                &format!("down {}", n + 1),
                down,
                false,
                n + 1 < v.points.len(),
            ) {
                self.ask(NavRequest::Move(vec![pt.id], 1));
            }
            let (over, click) = self.hit(&format!("remove {}", n + 1), cross, true);
            self.fill(cross, Theme::a(RED, if over { 0.3 } else { 0.12 }));
            self.text(cross, SMALL, RED, Align::Centre, "X");
            if over {
                self.tip("Delete", &["Delete this step. Undo puts it back."]);
            }
            if click {
                self.ask(NavRequest::Remove(vec![pt.id]));
            }
            let body = Rect::new(r.x, r.y, bx - r.x - self.u(4.0), r.h);
            let name = format!("step {}", n + 1);
            self.note(&name, body);
            let over = self.ctx.over(&body);
            if over && self.ctx.input.double_clicked(&body) {
                self.s.selected = vec![pt.id];
                match self.steer_why() {
                    Some(why) => self.tip("Go here next", &[why]),
                    None => self.ask(NavRequest::GoTo(pt.id)),
                }
            } else if over && self.ctx.input.clicked(&body) {
                self.select(pt.id, &ids);
            } else if over && self.ctx.input.right_clicked(&body) {
                if !self.s.selected.contains(&pt.id) {
                    self.s.selected = vec![pt.id];
                }
                let anchor = Rect::new(self.ctx.input.mouse.0, body.y, self.u(1.0), body.h);
                self.open(Pop::Step(pt.id), anchor);
            }
            let num = Rect::new(r.x + pad, r.y, num_w - pad, r.h);
            if next {
                self.text(
                    num,
                    SMALL,
                    self.t.accent,
                    Align::Left,
                    &format!("{} NEXT", n + 1),
                );
            } else {
                self.text(num, TEXT, t.dim, Align::Left, &format!("{}", n + 1));
            }
            let kind_colour = match pt.kind {
                NavKind::Point | NavKind::Checkpoint => t.text,
                NavKind::Other => t.faint,
                _ => self.t.accent,
            };
            let lr = Rect::new(r.x + num_w, r.y, label_w, r.h);
            self.text(lr, TEXT, kind_colour, Align::Left, &pt.label);
            let dr = Rect::new(lr.right(), r.y, body.right() - lr.right(), r.h);
            let (detail, colour) = match &pt.warn {
                Some(_) => (format!("{} (!)", pt.detail), RED),
                None => (pt.detail.clone(), t.dim),
            };
            self.text(dr, TEXT, colour, Align::Left, &detail);
            if let (Some(w), true) = (&pt.warn, self.ctx.over_quiet(&dr)) {
                let w = w.clone();
                self.tip(&pt.label, &[&w]);
            }
        }
    }

    /// An up or down arrow button.
    fn arrow(&mut self, name: &str, r: Rect, up: bool, usable: bool) -> bool {
        let (over, click) = self.hit(name, r, usable);
        let ground = if over {
            Theme::a(self.t.text, 0.16)
        } else {
            Theme::a(self.t.text, 0.06)
        };
        self.fill(r, ground);
        let mark = self.middle(r, 10.0, 6.0);
        let colour = if usable { self.t.text } else { self.t.faint };
        if up {
            kit::up_arrow(self.p, mark, colour);
        } else {
            kit::down_arrow(self.p, mark, colour);
        }
        if over && usable {
            self.tip(if up { "Move up" } else { "Move down" }, &[]);
        }
        click
    }

    /// A click on the step `id`: it alone, or with Ctrl added or taken out, or with Shift the
    /// steps from the last chosen to it.
    fn select(&mut self, id: u64, ids: &[u64]) {
        let input = &*self.ctx.input;
        if input.ctrl {
            if let Some(i) = self.s.selected.iter().position(|s| *s == id) {
                self.s.selected.remove(i);
            } else {
                self.s.selected.push(id);
            }
        } else if input.shift {
            let from = self
                .s
                .current()
                .and_then(|c| ids.iter().position(|i| *i == c));
            let to = ids.iter().position(|i| *i == id);
            if let (Some(a), Some(b)) = (from, to) {
                let (lo, hi) = (a.min(b), a.max(b));
                let mut chosen: Vec<u64> = ids[lo..=hi].to_vec();
                // The one clicked stays the current one.
                chosen.retain(|i| *i != id);
                chosen.push(id);
                self.s.selected = chosen;
            } else {
                self.s.selected = vec![id];
            }
        } else if self.s.selected == [id] {
            self.s.selected.clear();
        } else {
            self.s.selected = vec![id];
        }
    }

    /// The map of the route: its steps and the lines between them, the breadcrumbs, and where
    /// the character stands.
    #[allow(clippy::too_many_lines)]
    fn map(&mut self, r: Rect) {
        let t = self.t;
        self.fill(r, t.inset | 0xFF00_0000);
        self.rim(r, t.line);
        self.note("map", r);
        let v = self.s.view.clone();
        let mut all: Vec<(f32, f32)> = v.points.iter().filter_map(|p| p.at).collect();
        if v.crumbs_on {
            all.extend(v.crumbs.iter().map(|c| (c.0, c.1)));
        }
        all.extend(v.here);
        if all.is_empty() {
            let m = Rect::new(r.x, r.y + r.h / 2.0 - self.u(12.0), r.w, self.u(24.0));
            self.text(m, SMALL, t.dim, Align::Centre, "The route shows here.");
            return;
        }
        let (mut ns0, mut ns1, mut ew0, mut ew1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for (ns, ew) in &all {
            ns0 = ns0.min(*ns);
            ns1 = ns1.max(*ns);
            ew0 = ew0.min(*ew);
            ew1 = ew1.max(*ew);
        }
        // At least about forty metres across, square, with room round it.
        let span = (ns1 - ns0).max(ew1 - ew0).max(0.17) * 1.12;
        let (cns, cew) = ((ns0 + ns1) / 2.0, (ew0 + ew1) / 2.0);
        let inner = r.w.min(r.h) - self.u(16.0);
        let k = inner / span;
        let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let at = |ns: f32, ew: f32| (mx + (ew - cew) * k, my - (ns - cns) * k);
        let dot = |pen: &mut Self, (x, y): (f32, f32), size: f32, colour: u32| {
            let s = pen.u(size);
            pen.fill(Rect::new(x - s / 2.0, y - s / 2.0, s, s), colour);
        };
        if v.crumbs_on {
            let step = (v.crumbs.len() / 600).max(1);
            for c in v.crumbs.iter().step_by(step) {
                dot(self, at(c.0, c.1), 2.0, Theme::a(t.text, 0.35));
            }
        }
        // The lines between the steps, as dots a few pixels apart.
        let placed: Vec<(usize, (f32, f32))> = v
            .points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.at.map(|(ns, ew)| (i, at(ns, ew))))
            .collect();
        type Leg = ((f32, f32), (f32, f32), bool);
        let mut pairs: Vec<Leg> = placed.windows(2).map(|w| (w[0].1, w[1].1, false)).collect();
        if v.end == NavEnd::Loop && placed.len() > 2 {
            if let (Some(a), Some(b)) = (placed.last(), placed.first()) {
                pairs.push((a.1, b.1, true));
            }
        }
        for (a, b, closing) in pairs {
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let every = self.u(if closing { 7.0 } else { 4.0 });
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = ((len / every) as usize).min(400);
            for s in 1..n {
                #[allow(clippy::cast_precision_loss)]
                let f = s as f32 / n as f32;
                let colour = Theme::a(t.accent, if closing { 0.35 } else { 0.7 });
                dot(
                    self,
                    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f),
                    1.5,
                    colour,
                );
            }
        }
        let ids: Vec<u64> = v.points.iter().map(|p| p.id).collect();
        let mut picked = None;
        for (i, xy) in &placed {
            let p = &v.points[*i];
            let selected = self.s.selected.contains(&p.id);
            let next = v.next == Some(*i) && v.hunts;
            let (size, colour) = if next {
                (9.0, t.hi)
            } else if matches!(p.kind, NavKind::Point | NavKind::Checkpoint) {
                (6.0, t.accent)
            } else {
                (7.0, self.t.accent)
            };
            if selected {
                dot(self, *xy, size + 4.0, t.text);
            }
            dot(self, *xy, size, colour);
            let s = self.u(10.0);
            let hit = Rect::new(xy.0 - s / 2.0, xy.1 - s / 2.0, s, s);
            if self.ctx.over_quiet(&hit) {
                let words = format!("{}: {}", i + 1, p.label);
                self.tip(&words, &[&p.detail]);
                if self.ctx.input.clicked(&hit) {
                    picked = Some(p.id);
                }
            }
        }
        if let Some(id) = picked {
            self.select(id, &ids);
        }
        if let Some((ns, ew)) = v.here {
            let xy = at(ns, ew);
            dot(self, xy, 11.0, 0xFF00_0000);
            dot(self, xy, 8.0, t.text);
        }
        let metres = span / 1.12 * 240.0;
        let legend = Rect::new(
            r.x + self.u(6.0),
            r.bottom() - self.u(20.0),
            r.w - self.u(12.0),
            self.u(18.0),
        );
        self.text(
            legend,
            SMALL,
            t.dim,
            Align::Left,
            &format!("{metres:.0} metres across. You: ringed. Next: largest."),
        );
    }

    /// The editor of the step selected: its own setting, and what can be done with it.
    #[allow(clippy::too_many_lines)]
    fn selection(&mut self, r: Rect) {
        let v = self.s.view.clone();
        let chosen: Vec<u64> = self.s.selected.clone();
        if chosen.is_empty() || v.end == NavEnd::Follow {
            self.text(
                r,
                SMALL,
                self.t.dim,
                Align::Left,
                "Select a step to change it, move it, copy it or delete it.",
            );
            return;
        }
        let right = self.lay(
            Rect::new(
                r.right() - self.u(110.0 + 100.0 + 90.0 + 90.0 + 70.0 + 24.0),
                r.y,
                0.0,
                r.h,
            ),
            &[110.0, 100.0, 90.0, 90.0, 70.0],
        );
        let current = self.s.current().unwrap_or(chosen[0]);
        let steer = self.steer_why();
        let many = chosen.len() > 1;
        let go_why = if many {
            Some("Choose one step to walk to next.")
        } else {
            steer
        };
        if self.press(
            "go here next",
            right[0],
            "Go here next",
            Look::Plain,
            go_why,
        ) {
            self.ask(NavRequest::GoTo(current));
        }
        let me_why = if many {
            Some("Choose one step to move to where you stand.")
        } else if v.here.is_none() {
            Some("Your character's place is not known.")
        } else {
            None
        };
        if self.press("move to me", right[1], "Move to me", Look::Plain, me_why) {
            self.ask(NavRequest::MoveToMe(current));
        }
        if self.button("move up", right[2], "Move up", Look::Plain) {
            self.ask(NavRequest::Move(chosen.clone(), -1));
        }
        if self.button("duplicate", right[3], "Duplicate", Look::Plain) {
            self.ask(NavRequest::Duplicate(chosen.clone()));
        }
        if self.button("delete selected", right[4], "Delete", Look::Danger) {
            self.ask(NavRequest::Remove(chosen.clone()));
            self.s.selected.clear();
        }
        let left = Rect::new(r.x, r.y, right[0].x - r.x - self.u(10.0), r.h);
        if many {
            self.text(
                left,
                TEXT,
                self.t.text,
                Align::Left,
                &format!("{} steps selected.", chosen.len()),
            );
            return;
        }
        let Some((i, p)) = v
            .points
            .iter()
            .enumerate()
            .find(|(_, p)| p.id == current)
            .map(|(i, p)| (i, p.clone()))
        else {
            return;
        };
        let head = format!("Step {}:", i + 1);
        match p.kind {
            NavKind::Pause => {
                let cells = self.lay(left, &[70.0, 50.0, 70.0, 70.0]);
                self.label(cells[0], &head);
                self.text(cells[1], TEXT, self.t.dim, Align::Right, "Wait");
                let shown = tenths_words(p.ms / 100);
                if let Some(text) = self.typed(
                    "wait seconds",
                    "wait",
                    cells[2],
                    &shown,
                    self.t.accent,
                    Align::Right,
                    None,
                ) {
                    if let Some(t) = tenths_typed(&text, (0, 6000)) {
                        self.ask(NavRequest::Pause(p.id, t * 100));
                    }
                }
                self.text(cells[3], TEXT, self.t.dim, Align::Left, "seconds");
            }
            NavKind::Chat => {
                let w = (left.w / self.p.scale - 76.0 - 6.0).max(80.0);
                let cells = self.lay(left, &[70.0, w]);
                self.label(cells[0], &head);
                if let Some(text) = self.typed(
                    "chat line",
                    "chat",
                    cells[1],
                    &p.text,
                    self.t.accent,
                    Align::Left,
                    None,
                ) {
                    self.ask(NavRequest::Chat(p.id, text));
                }
            }
            NavKind::Jump => {
                let cells = self.lay(left, &[70.0, 50.0, 56.0, 50.0, 56.0, 70.0]);
                self.label(cells[0], &head);
                self.label(cells[1], "Facing");
                let jump = |heading: u32, power: u32, shift: bool| NavRequest::Jump {
                    id: p.id,
                    heading,
                    power,
                    shift,
                };
                if let Some(text) = self.typed(
                    "jump facing",
                    "facing",
                    cells[2],
                    &format!("{}", p.heading),
                    self.t.accent,
                    Align::Right,
                    None,
                ) {
                    if let Some(h) = whole_typed(&text, (0, 359)) {
                        self.ask(jump(h, p.power, p.shift));
                    }
                }
                self.label(cells[3], "Power");
                if let Some(text) = self.typed(
                    "jump power",
                    "power",
                    cells[4],
                    &format!("{}", p.power),
                    self.t.accent,
                    Align::Right,
                    None,
                ) {
                    if let Some(pw) = whole_typed(&text, (0, 100)) {
                        self.ask(jump(p.heading, pw, p.shift));
                    }
                }
                if self.ctx.over_quiet(&cells[2]) {
                    self.tip("Facing", &["Degrees clockwise from north, 0 to 359."]);
                }
                if self.ctx.over_quiet(&cells[4]) {
                    self.tip(
                        "Power",
                        &["How hard the jump is charged, in percent: 0 to 100."],
                    );
                }
                let look = if p.shift { Look::Lit } else { Look::Plain };
                if self.button_tip(
                    "jump walk",
                    cells[5],
                    "Walk",
                    look,
                    "Jump walking, Shift held.",
                ) {
                    self.ask(jump(p.heading, p.power, !p.shift));
                }
            }
            NavKind::Recall => {
                let cells = self.lay(left, &[70.0, 260.0]);
                self.label(cells[0], &head);
                let name = self.recall_name(p.spell);
                if self.choice("recall spell", cells[1], &name, self.t.accent, true) {
                    self.open(Pop::Recall(Some(p.id)), cells[1]);
                }
            }
            _ => {
                let words = format!("{head} {}. {}", p.label, p.detail);
                self.text(left, TEXT, self.t.text, Align::Left, &words);
            }
        }
    }

    /// A recall spell's name, as the world's spell table gives it.
    fn recall_name(&self, spell: u32) -> String {
        self.s
            .view
            .recalls
            .iter()
            .find(|(id, _)| *id == spell)
            .map_or_else(|| format!("Recall spell {spell}"), |(_, n)| n.clone())
    }

    /// The route's end, the hunt's steering, the route's own tools and the breadcrumbs.
    #[allow(clippy::too_many_lines)]
    fn tools(&mut self, r: Rect) {
        let row = (r.h - self.u(6.0)) / 2.0;
        let v = self.s.view.clone();
        let one = Rect::new(r.x, r.y, r.w, row);
        let cells = self.lay(
            one,
            &[80.0, 84.0, 60.0, 116.0, 80.0, 80.0, 80.0, 110.0, 64.0, 64.0],
        );
        self.label(cells[0], "At the end");
        let steps = self.steps_why();
        for (cell, end, label) in [
            (cells[1], NavEnd::Once, "Run once"),
            (cells[2], NavEnd::Loop, "Loop"),
            (cells[3], NavEnd::BackAndForth, "There and back"),
        ] {
            let look = if v.end == end { Look::Lit } else { Look::Plain };
            if self.press(&format!("end {label}"), cell, label, look, steps) && v.end != end {
                self.ask(NavRequest::End(end));
            }
        }
        let steer = self.steer_why();
        if self.press("nearest", cells[4], "Nearest", Look::Plain, steer) {
            self.ask(NavRequest::Nearest);
        }
        if steer.is_none() && self.ctx.over_quiet(&cells[4]) {
            self.tip("Nearest", &["Go on from the step nearest you."]);
        }
        if self.press("restart", cells[5], "Restart", Look::Plain, steer) {
            self.ask(NavRequest::Restart);
        }
        if steer.is_none() && self.ctx.over_quiet(&cells[5]) {
            self.tip("Restart", &["Start over at step 1."]);
        }
        let few = steps.or_else(|| {
            (v.points.len() < 2).then_some("There is nothing to turn round: fewer than two steps.")
        });
        if self.press("reverse", cells[6], "Reverse", Look::Plain, few) {
            self.ask(NavRequest::Reverse);
        }
        let tidy_why =
            steps.or_else(|| (v.points.len() < 3).then_some("Tidy up needs three steps or more."));
        if tidy_why.is_none() {
            if self.choice("tidy", cells[7], "Tidy up", self.t.text, true) {
                self.open(Pop::Tidy, cells[7]);
            }
            if self.ctx.over_quiet(&cells[7]) {
                self.tip(
                    "Tidy up",
                    &["Take out waypoints that lie on a straight line between their neighbours. Other steps stay."],
                );
            }
        } else if let Some(why) = tidy_why {
            self.off("tidy", cells[7], "Tidy up", why);
        }
        if self.s.confirm_clear {
            if self.button("clear yes", cells[8], "Clear!", Look::Danger) {
                self.ask(NavRequest::Clear);
                self.s.confirm_clear = false;
                self.s.selected.clear();
            }
            if self.ctx.over_quiet(&cells[8]) {
                self.tip(
                    "Clear",
                    &["Press again to take out every step. Undo puts them back."],
                );
            }
        } else {
            let empty = steps.or_else(|| v.points.is_empty().then_some("There are no steps."));
            if self.press("clear", cells[8], "Clear", Look::Danger, empty) {
                self.s.confirm_clear = true;
            }
        }
        let undo = (!v.can_undo).then_some(
            "Nothing to undo: Undo puts back the last delete, clear, tidy or route made.",
        );
        if self.press("undo", cells[9], "Undo", Look::Plain, undo) {
            self.ask(NavRequest::Undo);
        }

        let two = Rect::new(r.x, r.y + row + self.u(6.0), r.w, row);
        let cells = self.lay(two, &[120.0, 96.0, 120.0, 100.0, 130.0, 50.0, 64.0, 150.0]);
        let look = if v.crumbs_on { Look::Lit } else { Look::Plain };
        if self.button_tip(
            "breadcrumbs",
            cells[0],
            "Breadcrumbs",
            look,
            "Keep a trail of where you walk, shown on the map, to make a route of.",
        ) {
            self.ask(NavRequest::Crumbs(!v.crumbs_on));
        }
        let no_trail = if !v.crumbs_on {
            Some("Breadcrumbs are off.")
        } else if v.crumbs.len() < 2 {
            Some("Walk a little first: the trail is empty.")
        } else {
            None
        };
        if self.press(
            "clear trail",
            cells[1],
            "Clear trail",
            Look::Plain,
            no_trail,
        ) {
            self.ask(NavRequest::ClearCrumbs);
        }
        let trail_why = steps.or(no_trail);
        if self.press(
            "trail to route",
            cells[2],
            "Trail to route",
            Look::Plain,
            trail_why,
        ) {
            self.ask(NavRequest::TrailToRoute { back: false });
        }
        if trail_why.is_none() && self.ctx.over_quiet(&cells[2]) {
            self.tip(
                "Trail to route",
                &["The steps become your trail since your last portal or recall. Undo puts them back."],
            );
        }
        if self.press("trail back", cells[3], "Trail back", Look::Plain, trail_why) {
            self.ask(NavRequest::TrailToRoute { back: true });
        }
        if trail_why.is_none() && self.ctx.over_quiet(&cells[3]) {
            self.tip(
                "Trail back",
                &["The steps become your trail the other way round, run once: the way back to where you came in."],
            );
        }
        let dungeon_why = steps.or({
            if v.rooms_waited {
                Some("Finding this dungeon's rooms...")
            } else if !v.in_dungeon {
                Some("Go into a dungeon to make a route of its rooms.")
            } else {
                None
            }
        });
        if self.press(
            "dungeon route",
            cells[4],
            "Dungeon route",
            Look::Plain,
            dungeon_why,
        ) {
            self.ask(NavRequest::DungeonRoute);
        }
        if dungeon_why.is_none() && self.ctx.over_quiet(&cells[4]) {
            self.tip(
                "Dungeon route",
                &["A loop round every room of this dungeon, from the room you stand in. Undo puts the steps back."],
            );
        }
        self.label(cells[5], "Reach");
        if let Some(text) = self.typed(
            "reach",
            "reach",
            cells[6],
            &tenths_words(v.reach_tenths),
            self.t.accent,
            Align::Right,
            None,
        ) {
            if let Some(t) = tenths_typed(&text, REACH) {
                self.reach = Some(t);
            }
        }
        if self.ctx.over_quiet(&cells[6]) {
            self.tip(
                "Reach",
                &["How near a step counts as reached, metres (0.5 to 20). The RynthAi panel's Nav reach is the same."],
            );
        }
        self.off(
            "route in the world",
            cells[7],
            "Route in the world",
            "Pyreal draws no route in the world yet: the map here shows it.",
        );
    }

    /// Adding steps: where the character stands, by recording, and of each kind.
    #[allow(clippy::too_many_lines)]
    fn add_bar(&mut self, r: Rect) {
        let row = (r.h - self.u(12.0)) / 3.0;
        let v = self.s.view.clone();
        let steps = self.steps_why();
        let no_place = v
            .here
            .is_none()
            .then_some("Your character's place is not known.");
        let add_why = steps.or(no_place);
        let at = self.at();

        let one = Rect::new(r.x, r.y, r.w, row);
        let cells = self.lay(
            one,
            &[150.0, 150.0, 60.0, 64.0, 14.0, 100.0, 120.0, 124.0, 96.0],
        );
        if self.press(
            "add waypoint",
            cells[0],
            "Add waypoint here",
            Look::Plain,
            add_why,
        ) {
            self.ask(NavRequest::Add(NavNewStep::Point, at));
        }
        let recording = v.recording.is_some();
        let (label, look) = if recording {
            ("Stop recording", Look::Danger)
        } else {
            ("Record", Look::Plain)
        };
        if self.press("record", cells[1], label, look, steps) {
            self.ask(NavRequest::Record(!recording));
        }
        if steps.is_none() && !recording && self.ctx.over_quiet(&cells[1]) {
            self.tip(
                "Record",
                &["Walk the route: a waypoint is added at the end every spacing metres, and a portal step for each portal you go through."],
            );
        }
        self.label(cells[2], "Spacing");
        if let Some(text) = self.typed(
            "spacing",
            "spacing",
            cells[3],
            &tenths_words(v.spacing_tenths),
            self.t.accent,
            Align::Right,
            None,
        ) {
            if let Some(t) = tenths_typed(&text, SPACING) {
                self.ask(NavRequest::Spacing(t));
            }
        }
        if self.ctx.over_quiet(&cells[3]) {
            self.tip("Spacing", &["Metres between recorded waypoints, 1 to 50."]);
        }
        self.text(cells[4], TEXT, self.t.dim, Align::Left, "m");
        self.label(cells[5], "New steps go");
        let none = self.s.current().is_none();
        for (cell, ins, label) in [
            (cells[6], Insert::After, "After selected"),
            (cells[7], Insert::Before, "Before selected"),
            (cells[8], Insert::End, "At the end"),
        ] {
            let chosen = self.s.insert == ins;
            let look = if chosen { Look::Lit } else { Look::Plain };
            if self.button(&format!("insert {label}"), cell, label, look) {
                self.s.insert = ins;
            }
            if chosen && none && ins != Insert::End && self.ctx.over_quiet(&cell) {
                self.tip(label, &["With no step selected, new steps go at the end."]);
            }
        }

        let two = Rect::new(r.x, r.y + row + self.u(6.0), r.w, row);
        let cells = self.lay(two, &[100.0, 130.0, 150.0, 110.0, 110.0, 100.0, 90.0]);
        if self.press(
            "add checkpoint",
            cells[0],
            "Checkpoint",
            Look::Plain,
            add_why,
        ) {
            self.ask(NavRequest::Add(NavNewStep::Checkpoint, at));
        }
        let fit_why = add_why.or_else(|| {
            (v.points.len() < 2).then_some("Fitting a waypoint in needs two steps to go between.")
        });
        if self.press(
            "add fitted",
            cells[1],
            "Fit in waypoint",
            Look::Plain,
            fit_why,
        ) {
            self.ask(NavRequest::Add(NavNewStep::Fitted, NavAt::End));
        }
        if fit_why.is_none() && self.ctx.over_quiet(&cells[1]) {
            self.tip(
                "Fit in waypoint",
                &["A waypoint where you stand, put between the two steps whose line you are nearest."],
            );
        }
        let picked = v.picked.clone();
        let target_why = steps.or(match &picked {
            Some(p) if p.placed => None,
            Some(_) => Some("The selected object's place is not known."),
            None => Some("Select something in the game first."),
        });
        if self.press(
            "add at target",
            cells[2],
            "Waypoint at target",
            Look::Plain,
            target_why,
        ) {
            self.ask(NavRequest::Add(NavNewStep::AtTarget, at));
        }
        let pick_why = |ok: bool, what: &'static str| -> Option<&'static str> {
            steps.or(no_place).or_else(|| (!ok).then_some(what))
        };
        let portal = pick_why(
            picked.as_ref().is_some_and(|p| p.portal),
            "Select the portal in the game first.",
        );
        if self.press("add portal", cells[3], "Portal", Look::Plain, portal) {
            self.ask(NavRequest::Add(NavNewStep::Portal, at));
        }
        let vendor = pick_why(
            picked.as_ref().is_some_and(|p| p.vendor),
            "Select the vendor in the game first.",
        );
        if self.press("add vendor", cells[4], "Vendor", Look::Plain, vendor) {
            self.ask(NavRequest::Add(NavNewStep::Vendor, at));
        }
        let npc = pick_why(
            picked.as_ref().is_some_and(|p| p.person),
            "Select the person in the game first.",
        );
        if self.press("add npc", cells[5], "NPC", Look::Plain, npc) {
            self.ask(NavRequest::Add(NavNewStep::Npc, at));
        }
        if self.press("add jump", cells[6], "Jump", Look::Plain, add_why) {
            self.ask(NavRequest::Add(NavNewStep::Jump, at));
        }
        if add_why.is_none() && self.ctx.over_quiet(&cells[6]) {
            self.tip(
                "Jump",
                &["A jump where you stand, facing where you face, at 30 percent power."],
            );
        }

        let three = Rect::new(r.x, r.y + (row + self.u(6.0)) * 2.0, r.w, row);
        let cells = self.lay(
            three,
            &[40.0, 56.0, 12.0, 84.0, 44.0, 250.0, 84.0, 210.0, 92.0],
        );
        self.label(cells[0], "Wait");
        let seconds = if self.s.wait_seconds == 0 {
            3
        } else {
            self.s.wait_seconds
        };
        if let Some(text) = self.typed(
            "new wait",
            "new wait",
            cells[1],
            &format!("{seconds}"),
            self.t.accent,
            Align::Right,
            None,
        ) {
            if let Some(s) = whole_typed(&text, (1, 600)) {
                self.s.wait_seconds = s;
            }
        }
        self.text(cells[2], TEXT, self.t.dim, Align::Left, "s");
        if self.press("add wait", cells[3], "Add wait", Look::Plain, add_why) {
            self.ask(NavRequest::Add(NavNewStep::Pause(seconds * 1000), at));
        }
        self.label(cells[4], "Chat");
        let line = self.s.chat_line.clone();
        let shown = if line.is_empty() { "" } else { line.as_str() };
        if let Some(text) = self.typed(
            "new chat",
            "new chat",
            cells[5],
            shown,
            self.t.accent,
            Align::Left,
            None,
        ) {
            self.s.chat_line = text;
        }
        let chat_why = add_why.or_else(|| {
            self.s
                .chat_line
                .trim()
                .is_empty()
                .then_some("Type the line in the box first.")
        });
        if self.press("add chat", cells[6], "Add chat", Look::Plain, chat_why) {
            let text = self.s.chat_line.trim().to_owned();
            self.ask(NavRequest::Add(NavNewStep::Chat(text), at));
        }
        let spell = self.s.recall.unwrap_or(RECALLS[0]);
        let name = self.recall_name(spell);
        if self.choice(
            "new recall",
            cells[7],
            &name,
            self.t.accent,
            steps.is_none(),
        ) {
            self.open(Pop::Recall(None), cells[7]);
        }
        if self.press("add recall", cells[8], "Add recall", Look::Plain, add_why) {
            self.ask(NavRequest::Add(NavNewStep::Recall(spell), at));
        }
    }

    fn hint(&mut self, r: Rect) {
        let said = self.s.view.said.clone();
        let (text, colour) = said.map_or((HINT.to_owned(), self.t.dim), |s| (s, self.t.text));
        self.text(r, SMALL, colour, Align::Left, &text);
    }

    /// The list open, over everything else.
    pub(super) fn popups(&mut self, body: Rect) {
        let Some((pop, anchor)) = self.s.popup else {
            self.s.popup_rect = None;
            return;
        };
        let v = self.s.view.clone();
        let items: Vec<Item> = match pop {
            Pop::Routes => v
                .routes
                .iter()
                .map(|f| Item {
                    key: f.clone(),
                    label: f
                        .strip_suffix(".nav")
                        .or_else(|| f.strip_suffix(".NAV"))
                        .unwrap_or(f)
                        .to_owned(),
                    on: v.file.as_deref() == Some(f.as_str()),
                })
                .collect(),
            Pop::Recall(id) => {
                let now = id
                    .and_then(|id| v.points.iter().find(|p| p.id == id).map(|p| p.spell))
                    .or(self.s.recall);
                RECALLS
                    .iter()
                    .map(|s| Item {
                        key: s.to_string(),
                        label: self.recall_name(*s),
                        on: now == Some(*s),
                    })
                    .collect()
            }
            Pop::Tidy => TIDY
                .iter()
                .map(|t| Item {
                    key: t.to_string(),
                    label: format!("Within {} metres of a straight line", tenths_words(*t)),
                    on: false,
                })
                .collect(),
            Pop::Step(_) => {
                let mut items = Vec::new();
                let mut add = |key: &str, label: &str| {
                    items.push(Item {
                        key: key.into(),
                        label: label.into(),
                        on: false,
                    });
                };
                if self.steer_why().is_none() {
                    add("go", "Go here next");
                }
                if v.here.is_some() {
                    add("me", "Move to me");
                }
                add("up", "Move up");
                add("down", "Move down");
                add("copy", "Duplicate");
                add("delete", "Delete");
                items
            }
        };
        let Some(key) = self.list_popup(body, anchor, &items) else {
            return;
        };
        self.s.popup = None;
        match pop {
            Pop::Routes => self.ask(NavRequest::Open(key)),
            Pop::Recall(id) => {
                if let Ok(spell) = key.parse::<u32>() {
                    match id {
                        Some(id) => self.ask(NavRequest::Recall(id, spell)),
                        None => self.s.recall = Some(spell),
                    }
                }
            }
            Pop::Tidy => {
                if let Ok(t) = key.parse::<u32>() {
                    self.ask(NavRequest::Tidy(t));
                }
            }
            Pop::Step(id) => {
                let chosen = if self.s.selected.contains(&id) {
                    self.s.selected.clone()
                } else {
                    vec![id]
                };
                match key.as_str() {
                    "go" => self.ask(NavRequest::GoTo(id)),
                    "me" => self.ask(NavRequest::MoveToMe(id)),
                    "up" => self.ask(NavRequest::Move(chosen, -1)),
                    "down" => self.ask(NavRequest::Move(chosen, 1)),
                    "copy" => self.ask(NavRequest::Duplicate(chosen)),
                    "delete" => {
                        self.ask(NavRequest::Remove(chosen));
                        self.s.selected.clear();
                    }
                    _ => {}
                }
            }
        }
    }
}
