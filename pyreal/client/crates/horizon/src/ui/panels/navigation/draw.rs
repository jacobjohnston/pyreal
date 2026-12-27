//! The Navigation window's bands: the status with Start, the route bar, the step list and its
//! map, the selected step's bar, the add bar and the status line; and the menus their keys open.

use pyreal_rynthai_panel::flat::{self, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::icons::{accent, mix};
use pyreal_rynthai_panel::ui::Face;

use super::pen::{Item, Pen, CONTROL, ROW};
use super::{Naming, NavAt, NavEnd, NavKind, NavNewStep, NavRequest, Pop, NEW_WAIT_MS, TIDY};
use crate::draw::Rect;
use crate::ui::paint::Align;
use crate::ui::panels::dungeon_window::would_replace;

/// RynthAi's recall spells, by id, in its order: what a recall step can cast.
pub const RECALLS: [u32; 33] = [
    48, 2645, 2647, 1635, 1636, 157, 158, 1637, 2648, 2649, 2650, 2931, 2023, 2041, 2358, 2813,
    2941, 2943, 3865, 3929, 3930, 4084, 4198, 4213, 4907, 4908, 4909, 5175, 5330, 5541, 6150, 6321,
    6322,
];

/// What a follow route's step controls say.
const FOLLOW: &str =
    "A follow route has no steps to edit. Hunting a route follows the player it names.";
/// What Go Here Next and the like say for a route Hunting a route does not follow.
const NOT_HUNTED: &str = "Save the route first: Hunting a route follows the saved route open here.";
const META: &str = "The meta chooses the route now: turn the meta off to steer it here.";
/// The route list's first line: the route from where the character stands to the waypoint.
pub const TO_WAYPOINT: &str = "To Waypoint";
const TO_WAYPOINT_KEY: &str = ":to-waypoint";
const TO_WAYPOINT_SAYS: &str =
    "Works out the way from where you stand to your waypoint. Start walks it, with no need to save it.";
const NO_WAYPOINT: &str = "Set a waypoint first, on the Map or from a place in chat.";
/// The status line when nothing is said.
const HINT: &str =
    "Click a step to select it (Ctrl or Shift for more), double-click to walk to it next, right-click for more.";
const NO_PLACE: &str = "Your character's place is not known.";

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

/// A step's kind in a word, for the step bar's head.
const fn kind_word(kind: NavKind) -> &'static str {
    match kind {
        NavKind::Point => "Waypoint",
        NavKind::Checkpoint => "Checkpoint",
        NavKind::Portal => "Portal",
        NavKind::Recall => "Recall",
        NavKind::Item => "Item",
        NavKind::Pause => "Wait",
        NavKind::Chat => "Chat line",
        NavKind::Vendor => "Vendor",
        NavKind::Npc => "Person",
        NavKind::Jump => "Jump",
        NavKind::Other => "Step",
    }
}

impl Pen<'_, '_, '_, '_> {
    /// Why a step control can't be used: a follow route has no steps.
    pub(super) fn steps_why(&self) -> Option<&'static str> {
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

    /// Why Start can't be pressed.
    fn start_why(&self) -> Option<String> {
        let v = &self.s.view;
        v.run_refused.clone().or_else(|| {
            if v.meta_says.is_some() {
                Some(META.to_owned())
            } else if v.end == NavEnd::Follow {
                Some(FOLLOW.to_owned())
            } else if v.points.is_empty() {
                Some("The route has no steps: add some, or record it.".to_owned())
            } else if !v.hunts && v.file.is_none() {
                Some(NOT_HUNTED.to_owned())
            } else {
                None
            }
        })
    }

    /// Why a step can't be added where the character stands.
    fn add_why(&self) -> Option<&'static str> {
        self.steps_why()
            .or_else(|| self.s.view.here.is_none().then_some(NO_PLACE))
    }

    /// Whether the list `pop` is the one open.
    fn showing(&self, pop: Pop) -> bool {
        self.s.popup.is_some_and(|(p, _)| p == pop)
    }

    pub(super) fn body(&mut self, body: Rect) {
        let gap = self.u(6.0);
        let (x0, w) = (body.x, body.w);
        let ctl = self.u(CONTROL);
        let mut y = body.y;
        let status_h = self.u(26.0);
        self.status(Rect::new(x0, y, w, status_h));
        y += status_h + gap;
        self.route_bar(Rect::new(x0, y, w, ctl));
        y += ctl + gap;
        let foot_h = self.u(16.0);
        let foot = Rect::new(x0, body.bottom() - foot_h, w, foot_h);
        let add = Rect::new(x0, foot.y - self.u(6.0) - ctl, w, ctl);
        let rule = (add.y - self.u(8.0)).round();
        let step_h = self.u(20.0) + ctl;
        let step = Rect::new(x0, rule - self.u(8.0) - step_h, w, step_h);
        let main_h = (step.y - gap - y).max(self.u(ROW) * 4.0);
        let map_w = (w * 0.34).min(main_h - self.u(18.0)).max(0.0).round();
        let list = Rect::new(x0, y, w - map_w - gap, main_h);
        self.list(list);
        self.map(Rect::new(list.right() + gap, y, map_w, main_h));
        self.step_bar(step);
        let line = self.ui.t.line;
        flat::hairline(&mut self.ui, x0, rule, w, line);
        self.add_bar(add);
        self.foot(foot);
    }

    /// The status band: the run light and what the route is doing, and Start or Stop with the
    /// menu of where to start or go on from.
    fn status(&mut self, r: Rect) {
        let v = self.s.view.clone();
        let t = self.ui.t;
        let key_w = self.u(108.0);
        let band = Rect::new(r.x, r.y, r.w - key_w - self.u(6.0), r.h);
        flat::readout(&mut self.ui, band);
        let total = v.points.len();
        let (word, colour, lit) = if v.recording.is_some() {
            ("Recording", accent::RED_LIGHT, true)
        } else if v.following.is_some() {
            ("Following", t.accent, true)
        } else if v.running && v.hunts {
            ("Running", t.accent, true)
        } else if v.running {
            ("Hunting", t.accent, true)
        } else {
            ("Stopped", t.dim, false)
        };
        let d = self.u(8.0).round();
        let light = Rect::new(
            (band.x + self.u(10.0)).round(),
            (band.y + (band.h - d) / 2.0).round(),
            d,
            d,
        );
        let off = mix(t.line, t.dim, 0.4);
        flat::fill(&mut self.ui, light, 4.0, if lit { colour } else { off });
        let mut x = light.right() + self.u(8.0);
        x += self.caps(
            Rect::new(x, band.y, self.u(90.0), band.h),
            word,
            colour,
            Align::Left,
        ) + self.u(12.0);
        if let (true, true, Some(i), None) = (v.running, v.hunts, v.next, &v.following) {
            let figures = format!("STEP {} / {total}", i + 1);
            let text = t.text;
            let style = self.ui.style(Face::Dash10, text, 0.0);
            let fw = self.ui.measure(&style, &figures);
            self.text(
                Rect::new(x, band.y, fw + 1.0, band.h),
                Face::Dash10,
                text,
                Align::Left,
                &figures,
            );
            x += fw + self.u(12.0);
        }
        let doing = if let Some(n) = v.recording {
            match n {
                1 => "1 step taken. Walk the route.".to_owned(),
                n => format!("{n} steps taken. Walk the route."),
            }
        } else if let Some(doing) = &v.following {
            doing.clone()
        } else if v.running && v.hunts {
            let next = v.next.and_then(|i| v.points.get(i));
            if !v.progress.is_empty() {
                v.progress.clone()
            } else if let Some(p) = next {
                format!("Walking to {}", p.detail)
            } else {
                "Choosing the step to walk to.".to_owned()
            }
        } else if v.running {
            v.meta_says.clone().unwrap_or_else(|| {
                if v.no_route {
                    "Hunting a route has no route to walk. Save this one, then Start walks it."
                } else {
                    "Hunting a route follows another route."
                }
                .to_owned()
            })
        } else {
            let end = match v.end {
                NavEnd::Once => "walked once",
                NavEnd::Loop => "a loop",
                NavEnd::BackAndForth => "there and back",
                NavEnd::Follow => "a follow route",
            };
            let mut s = match total {
                1 => format!("1 step, {end}."),
                n => format!("{n} steps, {end}."),
            };
            if let Some(m) = &v.meta_says {
                s.push(' ');
                s.push_str(m);
            }
            s
        };
        let name = if v.dirty {
            format!("{} (not saved)", v.name)
        } else {
            v.name.clone()
        };
        let style = self.ui.style(Face::NarrowBold11, t.dim, 0.18);
        let nw = self
            .ui
            .measure(&style, &name.to_uppercase())
            .min(band.w * 0.4);
        let right = band.right() - self.u(10.0);
        let dim = t.dim;
        self.text(
            Rect::new(x, band.y, (right - nw - self.u(12.0) - x).max(0.0), band.h),
            Face::Narrow11,
            dim,
            Align::Left,
            &doing,
        );
        self.caps(
            Rect::new(right - nw, band.y, nw, band.h),
            &name,
            dim,
            Align::Right,
        );
        // Start, or Stop; and its menu.
        let kr = Rect::new(r.right() - key_w, r.y, key_w, r.h);
        let start_why = self.start_why();
        // Follow is on the menu, so it opens whether or not the route can be walked.
        let (name, label, look, menu) = if v.running || v.following.is_some() {
            ("stop", "Stop", Look::Lit, Look::Plain)
        } else {
            let look = start_why.as_deref().map_or(Look::Lit, Look::Off);
            ("start", "Start", look, Look::Plain)
        };
        let held = self.showing(Pop::Start);
        self.s.texts.push(label.to_owned());
        let (main, caret) =
            flat::split_key(&mut self.ui, name, kr, None, label, [look, menu], held);
        if main {
            if v.following.is_some() {
                self.ask(NavRequest::FollowOff);
            }
            if v.running || v.following.is_none() {
                self.run = Some(!v.running);
            }
        }
        if caret {
            self.open(Pop::Start, kr);
        }
    }

    /// The route bar: the route open and its file, the Route menu, how it ends and Undo; or the
    /// name being typed, or a question before a change that can't be taken back.
    fn route_bar(&mut self, r: Rect) {
        if self.s.naming.is_some()
            || self.s.confirm_replace.is_some()
            || self.s.confirm_delete
            || self.s.confirm_clear
        {
            self.route_question(r);
            return;
        }
        let v = self.s.view.clone();
        let t = self.ui.t;
        let gap = self.u(6.0);
        let mut x = r.x;
        x += self.caps(
            Rect::new(x, r.y, self.u(60.0), r.h),
            "Route",
            t.dim,
            Align::Left,
        ) + gap;
        let routes = Rect::new(x, r.y, self.u(132.0), r.h);
        let shown = if v.dirty {
            format!("{} *", v.name)
        } else {
            v.name.clone()
        };
        let look = if self.showing(Pop::Routes) {
            Look::Lit
        } else {
            Look::Plain
        };
        if self.choice("routes", routes, &shown, look) {
            self.open(Pop::Routes, routes);
        }
        if self.ui.ctx.over_quiet(&routes) && v.dirty {
            self.tip(
                "Routes",
                &["Opening another route drops the changes not saved here."],
            );
        }
        let no_file = v
            .file
            .is_none()
            .then_some("Use Save as in the Route menu to save your new route.");
        let save = Rect::new(routes.right() + gap, r.y, self.u(50.0), r.h);
        if self.press("save", save, "Save", Look::Plain, no_file) {
            self.ask(NavRequest::Save);
        }
        let menu = Rect::new(save.right() + gap, r.y, self.u(72.0), r.h);
        let held = self.showing(Pop::Route);
        self.s.texts.push("Route".to_owned());
        if flat::menu_key(
            &mut self.ui,
            "route",
            menu,
            None,
            "Route",
            Look::Plain,
            true,
            held,
        ) {
            self.open(Pop::Route, menu);
        }
        let undo = Rect::new(r.right() - self.u(24.0), r.y, self.u(24.0), r.h);
        let look = if v.can_undo {
            Look::Plain
        } else {
            Look::Off("There is nothing to undo.")
        };
        if flat::icon_key(
            &mut self.ui,
            "undo",
            undo,
            Glyph::Undo,
            look,
            None,
            "Undo\nPuts back the last delete, clear, simplify or map edit.",
        ) {
            self.ask(NavRequest::Undo);
        }
        let ends = Rect::new(
            undo.x - self.u(10.0) - self.u(276.0),
            r.y,
            self.u(276.0),
            r.h,
        );
        self.caps(
            Rect::new(menu.right(), r.y, ends.x - gap - menu.right(), r.h),
            "At the end",
            t.dim,
            Align::Right,
        );
        let chosen = match v.end {
            NavEnd::Once => Some(0),
            NavEnd::Loop => Some(1),
            NavEnd::BackAndForth => Some(2),
            NavEnd::Follow => None,
        };
        let labels = ["Once", "Loop", "There and back"];
        self.s.texts.extend(labels.iter().map(|l| (*l).to_owned()));
        let why = self.steps_why();
        if let Some(i) = flat::segments(&mut self.ui, "end", ends, &labels, chosen, why) {
            let end = [NavEnd::Once, NavEnd::Loop, NavEnd::BackAndForth][i];
            self.ask(NavRequest::End(end));
        }
    }

    /// The name typed for Save as or Rename, or the question before a replace, a delete or a
    /// clear.
    fn route_question(&mut self, r: Rect) {
        let v = self.s.view.clone();
        let t = self.ui.t;
        let gap = self.u(6.0);
        let ask = |pen: &Self, words: &str| -> (Rect, Rect, Rect) {
            let style = pen.ui.style(Face::Narrow11, t.text, 0.0);
            let w = pen.ui.measure(&style, words).min(r.w - pen.u(220.0));
            let at = Rect::new(r.x, r.y, w + pen.u(2.0), r.h);
            let yes = Rect::new(at.right() + pen.u(12.0), r.y, pen.u(96.0), r.h);
            let no = Rect::new(yes.right() + gap, r.y, pen.u(80.0), r.h);
            (at, yes, no)
        };
        if let Some(naming) = self.s.naming {
            let (what, shown) = match naming {
                Naming::SaveAs => ("Save as", String::new()),
                Naming::Rename => ("Rename to", v.name.clone()),
            };
            let mut x = r.x;
            x += self.caps(
                Rect::new(x, r.y, self.u(90.0), r.h),
                what,
                t.dim,
                Align::Left,
            ) + gap;
            let field = Rect::new(x, r.y, self.u(220.0), r.h);
            if let Some(text) = self.typed("route name", field, &shown, false) {
                if !text.trim().is_empty() {
                    match naming {
                        // Another route is written over only after a yes.
                        Naming::SaveAs => match would_replace(&v, text.trim()) {
                            Some(other) => self.s.confirm_replace = Some(other),
                            None => self.ask(NavRequest::SaveAs(text.trim().to_owned())),
                        },
                        Naming::Rename => self.ask(NavRequest::Rename(text.trim().to_owned())),
                    }
                    self.s.naming = None;
                }
            }
            let cancel = Rect::new(field.right() + gap, r.y, self.u(72.0), r.h);
            if self.key("cancel name", cancel, "Cancel", Look::Plain) {
                self.s.naming = None;
            }
            let dim = t.dim;
            self.text(
                Rect::new(
                    cancel.right() + self.u(10.0),
                    r.y,
                    r.right() - cancel.right(),
                    r.h,
                ),
                Face::Narrow11,
                dim,
                Align::Left,
                "Click the box, type the name and press Enter.",
            );
            return;
        }
        let text = t.text;
        if let Some(other) = self.s.confirm_replace.clone() {
            let name = other.rsplit_once('.').map_or(other.as_str(), |(n, _)| n);
            let words = format!("Replace the route {name}? Its old copy is kept.");
            let (at, yes, no) = ask(self, &words);
            self.text(at, Face::Narrow11, text, Align::Left, &words);
            if self.key("replace yes", yes, "Replace", Look::Danger) {
                self.ask(NavRequest::SaveOver(other.clone()));
                self.s.confirm_replace = None;
            }
            if self.key("replace no", no, "Cancel", Look::Plain) {
                self.s.confirm_replace = None;
            }
            return;
        }
        if self.s.confirm_delete {
            let words = format!("Delete the route file {}? It can't be undone.", v.name);
            let (at, yes, no) = ask(self, &words);
            self.text(at, Face::Narrow11, text, Align::Left, &words);
            if self.key("delete yes", yes, "Delete it", Look::Danger) {
                self.ask(NavRequest::Delete(v.file.clone().unwrap_or_default()));
                self.s.confirm_delete = false;
            }
            if self.key("delete no", no, "Keep it", Look::Plain) {
                self.s.confirm_delete = false;
            }
            return;
        }
        let words = format!("Clear every step of {}? Undo puts them back.", v.name);
        let (at, yes, no) = ask(self, &words);
        self.text(at, Face::Narrow11, text, Align::Left, &words);
        if self.key("clear yes", yes, "Clear all", Look::Danger) {
            self.ask(NavRequest::Clear);
            self.s.confirm_clear = false;
            self.s.selected.clear();
        }
        if self.key("clear no", no, "Cancel", Look::Plain) {
            self.s.confirm_clear = false;
        }
    }

    /// The steps as a table, with the one walked to next and the ones selected; the selected
    /// row carries its own Move up, Move down and Delete keys.
    #[allow(clippy::too_many_lines)]
    fn list(&mut self, area: Rect) {
        self.s.list_area = Some(area);
        let t = self.ui.t;
        flat::fill(&mut self.ui, area, flat::RADIUS, t.inset);
        flat::edge(&mut self.ui, area, flat::RADIUS, t.line);
        let v = self.s.view.clone();
        let dim = t.dim;
        if v.end == NavEnd::Follow {
            let who = v.follow_target.as_deref().unwrap_or("a player");
            let r = Rect::new(area.x, area.y + self.u(20.0), area.w, self.u(ROW));
            let words = format!("A follow route. Hunting a route keeps up with {who}.");
            self.text(r, Face::Narrow11, dim, Align::Centre, &words);
            return;
        }
        let row = self.u(ROW);
        let inner = Rect::new(area.x + 1.0, area.y + 1.0, area.w - 2.0, area.h - 2.0);
        let head = Rect::new(inner.x, inner.y, inner.w, row);
        let num_x = inner.x + self.u(8.0);
        let kind_x = inner.x + self.u(34.0);
        let kind_w = (inner.w * 0.28).clamp(self.u(80.0), self.u(140.0));
        let where_x = kind_x + kind_w;
        let columns = [
            ("#", num_x),
            ("Step", kind_x),
            ("Where or what it does", where_x),
        ];
        self.s
            .texts
            .extend(columns.iter().map(|(n, _)| (*n).to_owned()));
        flat::table_head(&mut self.ui, head, &columns);
        let top = head.bottom();
        if v.points.is_empty() {
            let r = Rect::new(inner.x, top + self.u(16.0), inner.w, row);
            self.text(
                r,
                Face::Narrow11,
                dim,
                Align::Centre,
                "Add a waypoint here or click Record and start walking.",
            );
            return;
        }
        let rows = Rect::new(inner.x, top, inner.w, inner.bottom() - top);
        let fit = (rows.h / row).floor().max(1.0);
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
                if at < self.s.list_scroll || at + row > self.s.list_scroll + rows.h {
                    self.s.list_scroll = (at - row).max(0.0);
                }
            }
        }
        let mut offset = self.s.list_scroll;
        let room = flat::scroll(&mut self.ui, "steps scroll", rows, content, &mut offset);
        self.s.list_scroll = offset;
        let first =
            usize::try_from(pyreal_primitives::num::to_i32((offset / row).floor())).unwrap_or(0);
        let count = usize::try_from(pyreal_primitives::num::to_i32(fit)).unwrap_or(1);
        let ids: Vec<u64> = v.points.iter().map(|p| p.id).collect();
        let current = self.s.current();
        let chosen = self.s.selected.clone();
        let last = v.points.len().saturating_sub(1);
        for (n, pt) in v.points.iter().enumerate().skip(first).take(count) {
            #[allow(clippy::cast_precision_loss)]
            // LINT-OK: the rows on screen.
            let ry = top + row * (n - first) as f32;
            let r = Rect::new(rows.x, ry, rows.w - room, row);
            let selected = chosen.contains(&pt.id);
            let next = v.next == Some(n) && v.hunts;
            flat::table_row(
                &mut self.ui,
                r,
                n,
                RowMark {
                    selected,
                    active: next,
                },
            );
            // The selected row's own keys take their press before the row does.
            let mut end = r.right() - self.u(4.0);
            if current == Some(pt.id) && self.steps_why().is_none() {
                let side = self.u(18.0);
                let kh = row - self.u(4.0);
                let keys = [
                    (
                        "row delete",
                        Glyph::Trash,
                        "Delete\nDelete the selected steps. Undo puts them back.",
                        None,
                        0,
                    ),
                    (
                        "row down",
                        Glyph::CaretDown,
                        "Move down",
                        (n == last).then_some("It is the last step."),
                        1,
                    ),
                    (
                        "row up",
                        Glyph::CaretUp,
                        "Move up",
                        (n == 0).then_some("It is the first step."),
                        -1,
                    ),
                ];
                for (name, g, tip, off, by) in keys {
                    let kr = Rect::new(end - side, r.y + self.u(2.0), side, kh);
                    end = kr.x - self.u(2.0);
                    let look = match (off, by) {
                        (Some(why), _) => Look::Off(why),
                        (None, 0) => Look::Danger,
                        _ => Look::Plain,
                    };
                    if flat::icon_key(&mut self.ui, name, kr, g, look, None, tip) {
                        if by == 0 {
                            self.ask(NavRequest::Remove(chosen.clone()));
                            self.s.selected.clear();
                        } else {
                            self.ask(NavRequest::Move(chosen.clone(), by));
                        }
                    }
                }
            }
            let body = Rect::new(r.x, r.y, end - r.x, r.h);
            let name = format!("step {}", n + 1);
            self.note(&name, body);
            let over = self.ui.ctx.over(&body);
            if over && self.ui.ctx.input.double_clicked(&body) {
                self.s.selected = vec![pt.id];
                match self.steer_why() {
                    Some(why) => self.tip("Go here next", &[why]),
                    None => self.ask(NavRequest::GoTo(pt.id)),
                }
            } else if over && self.ui.ctx.input.clicked(&body) {
                self.select(pt.id, &ids);
            } else if over && self.ui.ctx.input.right_clicked(&body) {
                if !self.s.selected.contains(&pt.id) {
                    self.s.selected = vec![pt.id];
                }
                let anchor = Rect::new(self.ui.ctx.input.mouse.0, body.y, self.u(1.0), body.h);
                self.open(Pop::Step(pt.id), anchor);
            }
            let num_colour = if next { t.hi } else { dim };
            self.text(
                Rect::new(num_x, r.y, kind_x - num_x - self.u(4.0), r.h),
                Face::Dash10,
                num_colour,
                Align::Left,
                &format!("{}", n + 1),
            );
            if next && self.ui.ctx.over_quiet(&body) {
                self.tip("Walked to next", &[]);
            }
            let kind_colour = match pt.kind {
                NavKind::Point | NavKind::Checkpoint => t.text,
                NavKind::Other => t.faint,
                _ => t.accent,
            };
            self.text(
                Rect::new(kind_x, r.y, kind_w - self.u(6.0), r.h),
                Face::Narrow11,
                kind_colour,
                Align::Left,
                &pt.label,
            );
            let dr = Rect::new(where_x, r.y, (body.right() - where_x).max(0.0), r.h);
            let figures = pt.detail.starts_with(|c: char| c.is_ascii_digit())
                && matches!(
                    pt.kind,
                    NavKind::Point | NavKind::Checkpoint | NavKind::Portal
                );
            let face = if figures {
                Face::Dash10
            } else {
                Face::Narrow11
            };
            let (detail, colour) = match &pt.warn {
                Some(_) => (format!("{} (!)", pt.detail), accent::RED_LIGHT),
                None => (pt.detail.clone(), if next { t.hi } else { dim }),
            };
            self.text(dr, face, colour, Align::Left, &detail);
            if let (Some(w), true) = (&pt.warn, self.ui.ctx.over_quiet(&dr)) {
                let w = w.clone();
                self.tip(&pt.label, &[&w]);
            }
        }
    }

    /// A click on the step `id`: it alone, or with Ctrl added or taken out, or with Shift the
    /// steps from the last chosen to it.
    pub(super) fn select(&mut self, id: u64, ids: &[u64]) {
        let input = &*self.ui.ctx.input;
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

    /// The map beside the list: the land or the dungeon under the route, its steps and the legs
    /// between them, the breadcrumbs and where the character stands, on the inset ground, with a
    /// short legend under it.
    fn map(&mut self, column: Rect) {
        let t = self.ui.t;
        let legend_h = self.u(72.0);
        let side = column.w.min(column.h - legend_h - self.u(2.0)).max(0.0);
        // Square, as the world map is.
        let r = Rect::new(column.x, column.y, side, side);
        flat::fill(&mut self.ui, r, flat::RADIUS, t.inset);
        self.note("map", r);
        let drawn = self.ground(r.inset(1.0));
        flat::edge(&mut self.ui, r, flat::RADIUS, t.line);
        let Some(drawn) = drawn else {
            self.text(
                r,
                Face::Narrow10,
                t.dim,
                Align::Centre,
                "The route shows here.",
            );
            return;
        };
        let legend = Rect::new(column.x, r.bottom() + self.u(2.0), side, legend_h);
        self.legend(legend, &drawn);
    }

    /// The bar of the step selected: its kind, its own setting, and what can be done with it.
    #[allow(clippy::too_many_lines)]
    fn step_bar(&mut self, r: Rect) {
        let v = self.s.view.clone();
        let t = self.ui.t;
        let chosen: Vec<u64> = self.s.selected.clone();
        let current = self.s.current();
        let found = current.and_then(|c| {
            v.points
                .iter()
                .enumerate()
                .find(|(_, p)| p.id == c)
                .map(|(i, p)| (i, p.clone()))
        });
        let head = match (&found, chosen.len()) {
            (_, n) if n > 1 => format!("{n} steps selected"),
            (Some((i, p)), _) => format!("Step {} \u{b7} {}", i + 1, kind_word(p.kind)),
            _ => "Step".to_owned(),
        };
        self.s.texts.push(head.clone());
        flat::section(&mut self.ui, r.x, r.y, r.w, &head);
        let ctl = self.u(CONTROL);
        let row = Rect::new(r.x, r.bottom() - ctl, r.w, ctl);
        let dim = t.dim;
        let Some((_, p)) = found.filter(|_| v.end != NavEnd::Follow) else {
            self.text(
                row,
                Face::Narrow11,
                dim,
                Align::Left,
                "Select a step to change it, move it, copy it or delete it.",
            );
            return;
        };
        let many = chosen.len() > 1;
        // From the right: Delete, Duplicate, Move down, Move up and Go here next.
        let side = self.u(24.0);
        let mut x = row.right();
        let keys: [(&str, Glyph, &str, Look<'_>); 4] = [
            (
                "delete selected",
                Glyph::Trash,
                "Delete\nDelete the selected steps. Undo puts them back.",
                Look::Danger,
            ),
            (
                "duplicate",
                Glyph::Copy,
                "Duplicate\nCopy the selected steps.",
                Look::Plain,
            ),
            ("move down", Glyph::CaretDown, "Move down", Look::Plain),
            ("move up", Glyph::CaretUp, "Move up", Look::Plain),
        ];
        for (name, g, tip, look) in keys {
            let kr = Rect::new(x - side, row.y, side, row.h);
            x = kr.x - self.u(3.0);
            if flat::icon_key(&mut self.ui, name, kr, g, look, None, tip) {
                match name {
                    "delete selected" => {
                        self.ask(NavRequest::Remove(chosen.clone()));
                        self.s.selected.clear();
                    }
                    "duplicate" => self.ask(NavRequest::Duplicate(chosen.clone())),
                    "move down" => self.ask(NavRequest::Move(chosen.clone(), 1)),
                    _ => self.ask(NavRequest::Move(chosen.clone(), -1)),
                }
            }
        }
        let go = Rect::new(x - self.u(5.0) - self.u(104.0), row.y, self.u(104.0), row.h);
        let go_why = if many {
            Some("Choose one step to walk to next.")
        } else {
            self.steer_why()
        };
        if self.press("go here next", go, "Go here next", Look::Plain, go_why) {
            self.ask(NavRequest::GoTo(p.id));
        }
        if many {
            return;
        }
        let gap = self.u(6.0);
        let room = go.x - self.u(12.0);
        let mut x = row.x;
        match p.kind {
            NavKind::Pause => {
                x += self.caps(
                    Rect::new(x, row.y, self.u(60.0), row.h),
                    "Wait",
                    dim,
                    Align::Left,
                ) + gap;
                let field = Rect::new(x, row.y, self.u(56.0), row.h);
                if let Some(text) =
                    self.typed("wait seconds", field, &tenths_words(p.ms / 100), true)
                {
                    if let Some(t) = tenths_typed(&text, (0, 6000)) {
                        self.ask(NavRequest::Pause(p.id, t * 100));
                    }
                }
                self.text(
                    Rect::new(field.right() + self.u(4.0), row.y, self.u(60.0), row.h),
                    Face::Narrow11,
                    dim,
                    Align::Left,
                    "seconds",
                );
            }
            NavKind::Chat => {
                x += self.caps(
                    Rect::new(x, row.y, self.u(80.0), row.h),
                    "Chat line",
                    dim,
                    Align::Left,
                ) + gap;
                let field = Rect::new(x, row.y, (room - x).max(self.u(80.0)), row.h);
                if let Some(text) = self.typed("chat line", field, &p.text, false) {
                    self.ask(NavRequest::Chat(p.id, text));
                }
            }
            NavKind::Jump => {
                let jump = |heading: u32, power: u32, shift: bool| NavRequest::Jump {
                    id: p.id,
                    heading,
                    power,
                    shift,
                };
                x += self.caps(
                    Rect::new(x, row.y, self.u(60.0), row.h),
                    "Facing",
                    dim,
                    Align::Left,
                ) + self.u(4.0);
                let facing = Rect::new(x, row.y, self.u(44.0), row.h);
                if let Some(text) =
                    self.typed("jump facing", facing, &format!("{}", p.heading), true)
                {
                    if let Some(h) = whole_typed(&text, (0, 359)) {
                        self.ask(jump(h, p.power, p.shift));
                    }
                }
                if self.ui.ctx.over_quiet(&facing) {
                    self.tip("Facing", &["Degrees clockwise from north, 0 to 359."]);
                }
                x = facing.right() + self.u(10.0);
                x += self.caps(
                    Rect::new(x, row.y, self.u(60.0), row.h),
                    "Power",
                    dim,
                    Align::Left,
                ) + self.u(4.0);
                let power = Rect::new(x, row.y, self.u(44.0), row.h);
                if let Some(text) = self.typed("jump power", power, &format!("{}", p.power), true) {
                    if let Some(pw) = whole_typed(&text, (0, 100)) {
                        self.ask(jump(p.heading, pw, p.shift));
                    }
                }
                if self.ui.ctx.over_quiet(&power) {
                    self.tip(
                        "Power",
                        &["How hard the jump is charged, in percent: 0 to 100."],
                    );
                }
                x = power.right() + self.u(10.0);
                let walk = Rect::new(x, row.y, self.u(74.0), row.h);
                self.s.texts.push("Walking".to_owned());
                if let Some(on) = flat::check(
                    &mut self.ui,
                    "jump walk",
                    walk,
                    "Walking",
                    p.shift,
                    Look::Plain,
                ) {
                    self.ask(jump(p.heading, p.power, on));
                }
                if self.ui.ctx.over_quiet(&walk) {
                    self.tip("Walking", &["Jump walking, Shift held."]);
                }
                let mine = Rect::new(walk.right() + gap, row.y, self.u(96.0), row.h);
                if self.key_tip(
                    "jump mine",
                    mine,
                    "Face my way",
                    Look::Plain,
                    "Face the jump the way your character faces now.",
                ) {
                    self.ask(NavRequest::JumpMine(p.id));
                }
                let try_it = Rect::new(mine.right() + gap, row.y, self.u(60.0), row.h);
                if self.key_tip(
                    "jump try",
                    try_it,
                    "Try it",
                    Look::Plain,
                    "Jump here now, the way this step jumps, to see where it lands.",
                ) {
                    self.ask(NavRequest::TryJump(p.id));
                }
            }
            NavKind::Recall => {
                x += self.caps(
                    Rect::new(x, row.y, self.u(60.0), row.h),
                    "Recall",
                    dim,
                    Align::Left,
                ) + gap;
                let field = Rect::new(x, row.y, self.u(220.0).min(room - x), row.h);
                let name = self.recall_name(p.spell);
                let look = if self.showing(Pop::Recall(p.id)) {
                    Look::Lit
                } else {
                    Look::Plain
                };
                if self.choice("recall spell", field, &name, look) {
                    self.open(Pop::Recall(p.id), field);
                }
            }
            _ => {
                let words = format!("{}. {}", p.label, p.detail);
                let text = t.text;
                self.text(
                    Rect::new(x, row.y, room - x, row.h),
                    Face::Narrow11,
                    text,
                    Align::Left,
                    &words,
                );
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

    /// The add bar: a waypoint where the character stands, the other kinds of step, recording,
    /// and where new steps go.
    fn add_bar(&mut self, r: Rect) {
        let v = self.s.view.clone();
        let gap = self.u(6.0);
        let add_why = self.add_why();
        let here = Rect::new(r.x, r.y, self.u(132.0), r.h);
        self.s.texts.push("Waypoint here".to_owned());
        let look = add_why.map_or(Look::Lit, Look::Off);
        if flat::menu_key(
            &mut self.ui,
            "add waypoint",
            here,
            Some(Glyph::Plus),
            "Waypoint here",
            look,
            false,
            false,
        ) {
            self.add(NavNewStep::Point, false);
        }
        if add_why.is_none() && self.ui.ctx.over_quiet(&here) {
            self.tip("Waypoint here", &["Add a waypoint where you stand."]);
        }
        let kinds = Rect::new(here.right() + gap, r.y, self.u(96.0), r.h);
        let held = self.showing(Pop::Add);
        self.s.texts.push("Add step".to_owned());
        let look = self.steps_why().map_or(Look::Plain, Look::Off);
        if flat::menu_key(
            &mut self.ui,
            "add step",
            kinds,
            None,
            "Add step",
            look,
            true,
            held,
        ) {
            self.open(Pop::Add, kinds);
        }
        let recording = v.recording.is_some();
        let (label, look, w) = if recording {
            ("Stop recording", Look::Lit, 128.0)
        } else {
            ("Record", Look::Plain, 84.0)
        };
        let rec = Rect::new(kinds.right() + gap, r.y, self.u(w), r.h);
        let steps = self.steps_why();
        if self.press("record", rec, label, look, steps) {
            self.ask(NavRequest::Record(!recording));
        }
        if steps.is_none() && !recording && self.ui.ctx.over_quiet(&rec) {
            self.tip(
                "Record",
                &["Walk the route: a waypoint is added at the end every Record Spacing meters, and a portal step for each portal you go through. Record Spacing is on the Navigation tab of the RynthSuite Settings window."],
            );
        }
        let where_to = match self
            .s
            .current()
            .and_then(|c| v.points.iter().position(|p| p.id == c))
        {
            Some(i) => format!("New steps go after step {}.", i + 1),
            None => "New steps go at the end.".to_owned(),
        };
        let dim = self.ui.t.dim;
        let x = rec.right() + self.u(12.0);
        self.text(
            Rect::new(x, r.y, (r.right() - x).max(0.0), r.h),
            Face::Narrow11,
            dim,
            Align::Left,
            &where_to,
        );
    }

    /// The line of what was last done, or how the list is used.
    fn foot(&mut self, r: Rect) {
        let t = self.ui.t;
        let (text, colour) = self
            .s
            .note
            .clone()
            .or_else(|| self.s.view.said.clone())
            .map_or((HINT.to_owned(), t.dim), |s| (s, t.text));
        self.text(r, Face::Narrow10, colour, Align::Left, &text);
    }

    /// The items of the Start menu: where the route starts, or goes on from while it runs.
    fn start_items(&self) -> Vec<Item> {
        let v = &self.s.view;
        let why = if v.running {
            self.steer_why().map(str::to_owned)
        } else {
            self.start_why()
        };
        let one = match self.s.selected.len() {
            0 => Some("Select a step first."),
            1 => None,
            _ => Some("Choose one step to walk to next."),
        };
        let verb = if v.running { "Go to" } else { "Start from" };
        let player = v.picked.as_ref().filter(|p| p.player);
        let no_player = player.is_none().then_some("Select a player first.");
        let follow = player.map_or_else(
            || "Follow the selected player".to_owned(),
            |p| format!("Follow {}", p.name),
        );
        vec![
            Item::new("first", &format!("{verb} step 1")).not(why.as_deref()),
            Item::new("nearest", &format!("{verb} the nearest step")).not(why.as_deref()),
            Item::new("selected", &format!("{verb} the selected step")).not(why.as_deref().or(one)),
            Item::new("follow leader", "Follow the fellowship leader")
                .ruled()
                .not(v.follow_refused.as_deref())
                .says("Follow the fellowship leader instead of a route. Enable Follow Through Portals to follow through portals."),
            Item::new("follow player", &follow)
                .not(v.follow_refused.as_deref().or(no_player))
                .says("Follow the selected player instead of a route."),
        ]
    }

    /// The items of the Route menu: what is done to the whole route.
    fn route_items(&self) -> Vec<Item> {
        let v = &self.s.view;
        let steps = self.steps_why();
        let no_file = v
            .file
            .is_none()
            .then_some("Use Save as to save this route.");
        let no_trail = if !v.crumbs_on {
            Some("Breadcrumbs are off.")
        } else if v.crumbs.len() < 2 {
            Some("Walk a little first: the trail is empty.")
        } else {
            None
        };
        let trail_why = steps.or(no_trail);
        let dungeon_why = steps.or(if v.rooms_waited {
            Some("Laying this dungeon's patrol...")
        } else if !v.in_dungeon {
            Some("Go into a dungeon to make a route of its patrol.")
        } else {
            None
        });
        let few = steps.or_else(|| {
            (v.points.len() < 2).then_some("There is nothing to turn round: fewer than two steps.")
        });
        let tidy_why =
            steps.or_else(|| (v.points.len() < 3).then_some("Simplify needs three steps or more."));
        let empty = steps.or_else(|| v.points.is_empty().then_some("There are no steps."));
        vec![
            Item::new("new", "New route").says("A new, empty route. Save it under a name for Hunting a route to follow it."),
            Item::new("trail", "New from my trail").not(trail_why).says("A new route from your trail since your last portal or recall, walked once and not saved. The route open is left as it was."),
            Item::new("back", "New Route from Reversed Trail").not(trail_why).says("Create an unsaved, single-pass route that follows your trail back to the last portal or recall. Travel does not start automatically. Use Save as to keep the route."),
            Item::new("dungeon", "New from the dungeon patrol").not(dungeon_why).says("The lap the Dungeon Patrol walks from where you stand, as a new loop that is not saved. The route open is left as it was. Its doorway points are kept when you save it."),
            Item::new("save as", "Save as\u{2026}").ruled().says("Save the route under a new name. Hunting a route follows it."),
            Item::new("rename", "Rename\u{2026}").not(no_file),
            Item::new("reverse", "Reverse").not(few).says("Turn the route round."),
            Item::new("tidy", "Simplify\u{2026}").not(tidy_why).says("Take out waypoints that lie close to the line between the waypoints kept. Other steps stay, and so does the step walked to next. Undo puts them back."),
            Item::new("clear", "Clear all steps\u{2026}").not(empty),
            Item::new("clear trail", "Clear my trail").not(no_trail).ruled(),
            Item::new("delete", "Delete route file\u{2026}").not(no_file).ruled(),
        ]
    }

    /// The items of the Add Step menu, each greyed with why it can't be added now.
    fn add_items(&self) -> Vec<Item> {
        let v = &self.s.view;
        let steps = self.steps_why();
        let add_why = self.add_why();
        let picked = v.picked.clone();
        let target_why = steps.or(match &picked {
            Some(p) if p.placed => None,
            Some(_) => Some("The selected object's place is not known."),
            None => Some("Select something in the game first."),
        });
        let fit_why = add_why.or_else(|| {
            (v.points.len() < 2).then_some("Fitting a waypoint in needs two steps to go between.")
        });
        let pick_why = |ok: bool, what: &'static str| -> Option<&'static str> {
            add_why.or_else(|| (!ok).then_some(what))
        };
        let portal = pick_why(
            picked.as_ref().is_some_and(|p| p.portal),
            "Select the portal in the game first.",
        );
        let vendor = pick_why(
            picked.as_ref().is_some_and(|p| p.vendor),
            "Select the vendor in the game first.",
        );
        let npc = pick_why(
            picked.as_ref().is_some_and(|p| p.person),
            "Select the person in the game first.",
        );
        vec![
            Item::new("target", "Waypoint at my target").not(target_why).says("A waypoint where the object selected in the game stands."),
            Item::new("fitted", "Waypoint between the nearest steps").not(fit_why).says("A waypoint where you stand, put between the two steps whose line you are nearest."),
            Item::new("checkpoint", "Checkpoint here").not(add_why).says("A checkpoint where you stand: walked as a waypoint is."),
            Item::new("portal", "Use the selected portal").not(portal).ruled(),
            Item::new("vendor", "Visit the selected vendor").not(vendor),
            Item::new("npc", "Talk to the selected person").not(npc),
            Item::new("jump", "Jump here").not(add_why).ruled().says("A jump where you stand, facing where you face, at 30 percent power."),
            Item::new("wait", "Wait").not(add_why).says("A wait of 3 seconds. Set its length in the step bar."),
            Item::new("chat", "Chat line").not(add_why).says("A step that types a line. Type the line in the step bar."),
            Item::new("recall", "Recall").not(add_why).says("A step that casts Lifestone Recall. Choose the recall in the step bar."),
        ]
    }

    /// The items of a step's right-click menu.
    fn step_items(&self) -> Vec<Item> {
        let v = &self.s.view;
        let many = self.s.selected.len() > 1;
        let go = if many {
            Some("Choose one step to walk to next.")
        } else {
            self.steer_why()
        };
        let me = if many {
            Some("Choose one step to move to where you stand.")
        } else if v.here.is_none() {
            Some(NO_PLACE)
        } else {
            None
        };
        vec![
            Item::new("go", "Go here next").not(go),
            Item::new("me", "Move to me").not(me),
            Item::new("up", "Move up"),
            Item::new("down", "Move down"),
            Item::new("copy", "Duplicate"),
            Item::new("delete", "Delete"),
        ]
    }

    /// The list or menu open, over everything else.
    #[allow(clippy::too_many_lines)]
    pub(super) fn popups(&mut self, body: Rect) {
        let Some((pop, anchor)) = self.s.popup else {
            self.s.popup_rect = None;
            return;
        };
        let v = self.s.view.clone();
        let items: Vec<Item> = match pop {
            Pop::Routes => {
                let to = Item {
                    on: v.to_waypoint,
                    ..Item::new(TO_WAYPOINT_KEY, TO_WAYPOINT)
                }
                .not((!self.waypoint).then_some(NO_WAYPOINT))
                .says(TO_WAYPOINT_SAYS);
                let files = v.routes.iter().enumerate().map(|(i, f)| {
                    let item = Item {
                        on: v.file.as_deref() == Some(f.as_str()),
                        ..Item::new(
                            f,
                            f.strip_suffix(".nav")
                                .or_else(|| f.strip_suffix(".NAV"))
                                .unwrap_or(f),
                        )
                    };
                    if i == 0 {
                        item.ruled()
                    } else {
                        item
                    }
                });
                std::iter::once(to).chain(files).collect()
            }
            Pop::Recall(id) => {
                let now = v.points.iter().find(|p| p.id == id).map(|p| p.spell);
                RECALLS
                    .iter()
                    .map(|s| Item {
                        on: now == Some(*s),
                        ..Item::new(&s.to_string(), &self.recall_name(*s))
                    })
                    .collect()
            }
            Pop::Tidy => TIDY
                .iter()
                .map(|t| {
                    Item::new(
                        &t.to_string(),
                        &format!("Within {} meters of the line", tenths_words(*t)),
                    )
                })
                .collect(),
            Pop::Step(_) => self.step_items(),
            Pop::Start => self.start_items(),
            Pop::Route => self.route_items(),
            Pop::Add => self.add_items(),
        };
        let Some((key, line)) = self.list_popup(body, anchor, &items) else {
            return;
        };
        self.s.popup = None;
        match pop {
            Pop::Routes if key == TO_WAYPOINT_KEY => self.to_waypoint = true,
            Pop::Routes => self.ask(NavRequest::Open(key)),
            Pop::Recall(id) => {
                if let Ok(spell) = key.parse::<u32>() {
                    self.ask(NavRequest::Recall(id, spell));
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
            Pop::Start if key == "follow leader" => self.ask(NavRequest::Follow(None)),
            Pop::Start if key == "follow player" => {
                let name = v.picked.as_ref().map(|p| p.name.clone());
                self.ask(NavRequest::Follow(name));
            }
            Pop::Start => {
                match key.as_str() {
                    "first" => self.ask(NavRequest::Restart),
                    "nearest" => self.ask(NavRequest::Nearest),
                    _ => {
                        if let Some(id) = self.s.current() {
                            self.ask(NavRequest::GoTo(id));
                        }
                    }
                }
                if !v.running {
                    self.run = Some(true);
                }
            }
            Pop::Route => match key.as_str() {
                "new" => self.ask(NavRequest::New),
                "trail" => self.ask(NavRequest::TrailToRoute { back: false }),
                "back" => self.ask(NavRequest::TrailToRoute { back: true }),
                "dungeon" => self.ask(NavRequest::DungeonRoute),
                "save as" => self.s.naming = Some(Naming::SaveAs),
                "rename" => self.s.naming = Some(Naming::Rename),
                "reverse" => self.ask(NavRequest::Reverse),
                // Simplify's choices hang beside its line.
                "tidy" => {
                    let at = Rect::new(line.right() + self.u(2.0), line.y - self.u(6.0), 1.0, 0.0);
                    self.open(Pop::Tidy, at);
                }
                "clear" => self.s.confirm_clear = true,
                "clear trail" => self.ask(NavRequest::ClearCrumbs),
                "delete" => self.s.confirm_delete = true,
                _ => {}
            },
            Pop::Add => match key.as_str() {
                "target" => self.add(NavNewStep::AtTarget, false),
                "fitted" => self.ask(NavRequest::Add(NavNewStep::Fitted, NavAt::End)),
                "checkpoint" => self.add(NavNewStep::Checkpoint, false),
                "portal" => self.add(NavNewStep::Portal, false),
                "vendor" => self.add(NavNewStep::Vendor, false),
                "npc" => self.add(NavNewStep::Npc, false),
                "jump" => self.add(NavNewStep::Jump, true),
                "wait" => self.add(NavNewStep::Pause(NEW_WAIT_MS), true),
                "chat" => self.add(NavNewStep::Chat(String::new()), true),
                "recall" => self.add(NavNewStep::Recall(RECALLS[0]), true),
                _ => {}
            },
        }
    }
}
