//! The Level VIII Scrolls window, as the scroll-scribe script's: what can be made now, the
//! scrolls carried to read, what each unknown spell still lacks and the pieces carried, with
//! Make, Make One of Each (asked first), Read, Read All and Stop. It opens from Auto-Loot's row.
//!
//! Horizon only draws: the run controller hands over a [`ScribeView`], and each button goes back
//! as its `/ra scribe` word.

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// A scroll the window lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScribeRow {
    /// The spell's name.
    pub name: String,
    pub count: u32,
    /// The character knows the spell.
    pub known: bool,
    /// What it would be made from.
    pub uses: String,
}

/// Scroll crafting as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScribeView {
    /// What can be made now.
    pub make: Vec<ScribeRow>,
    /// The level VIII scrolls carried.
    pub read: Vec<ScribeRow>,
    /// Unknown spells that can't be made yet, and what each lacks.
    pub missing: Vec<(String, String)>,
    /// The pieces carried, by kind.
    pub carried: Vec<(String, Vec<(String, u32)>)>,
    pub read_after: bool,
    pub hide_known: bool,
    /// The step running now.
    pub step: Option<String>,
    /// How the last job went.
    pub last: Option<String>,
    /// What Make One of Each would make, while it waits for the answer.
    pub confirm: Option<String>,
}

/// The window's pages, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Make,
    Read,
    Missing,
    Carry,
}

impl Page {
    pub const ALL: [Self; 4] = [Self::Make, Self::Read, Self::Missing, Self::Carry];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Make => "Make",
            Self::Read => "Read",
            Self::Missing => "Missing",
            Self::Carry => "What You Carry",
        }
    }
}

/// What the window keeps of its own.
#[derive(Debug, Default)]
pub struct ScribePanel {
    pub page: Page,
    /// Part of a spell's name to look for.
    pub find: String,
    scroll: f32,
    /// The controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line the window showed this frame, for tests.
    pub texts: Vec<String>,
}

pub const NO_CHARACTER: &str = "Needs a character in the world.";
pub const NOTHING_TO_MAKE: &str = "Nothing can be made from what you carry.";
pub const NOTHING_TO_READ: &str = "You carry no level VIII scrolls.";
pub const NOTHING_MISSING: &str = "No spell you don't know is waiting for pieces.";
pub const NOTHING_CARRIED: &str =
    "You carry no quills, inks, glyphs, Mana Scarabs or level VIII scrolls.";
pub const READ_AFTER: &str = "Read it after making.";
pub const HIDE_KNOWN: &str = "Hide spells you know.";
pub const MAKE_ALL: &str = "Make One of Each I Don't Know";
pub const READ_ALL: &str = "Read All I Don't Know";
pub const FIND_HINT: &str = "Find a spell";
/// The Find box's text-box id.
const FIND_FIELD: u32 = 0x0C4A_7900;

/// A row of the list: its text, whether it is dimmed, and its button's name, caption and words.
struct Line {
    text: String,
    under: String,
    dim: bool,
    button: Option<(String, &'static str, Vec<String>)>,
}

/// The `/ra scribe` words for `rest`.
fn words(rest: &[&str]) -> Vec<String> {
    std::iter::once("scribe")
        .chain(rest.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// A verb's words for the spell `name`, as typing it would split them.
fn named(verb: &str, name: &str) -> Vec<String> {
    let mut w = words(&[verb]);
    w.extend(name.split_whitespace().map(str::to_owned));
    w
}

/// The page's rows under what is looked for.
fn lines(view: &ScribeView, page: Page, find: &str) -> Vec<Line> {
    let find = find.trim().to_lowercase();
    let wanted = |name: &str| name.to_lowercase().contains(&find);
    let busy = view.step.is_some();
    match page {
        Page::Make => view
            .make
            .iter()
            .filter(|r| wanted(&r.name) && !(view.hide_known && r.known))
            .map(|r| Line {
                text: format!(
                    "{} x{}{}",
                    r.name,
                    r.count,
                    if r.known { " (known)" } else { "" }
                ),
                under: r.uses.clone(),
                dim: r.known,
                button: (!busy).then(|| {
                    (
                        format!("scribe make {}", r.name),
                        "Make",
                        named("make", &r.name),
                    )
                }),
            })
            .collect(),
        Page::Read => view
            .read
            .iter()
            .filter(|r| wanted(&r.name))
            .map(|r| Line {
                text: format!(
                    "{} x{}{}",
                    r.name,
                    r.count,
                    if r.known { " (you know it)" } else { "" }
                ),
                under: String::new(),
                dim: r.known,
                button: (!busy && !r.known).then(|| {
                    (
                        format!("scribe read {}", r.name),
                        "Read",
                        named("read", &r.name),
                    )
                }),
            })
            .collect(),
        Page::Missing => view
            .missing
            .iter()
            .filter(|(n, _)| wanted(n))
            .map(|(n, needs)| Line {
                text: n.clone(),
                under: format!("Needs {needs}"),
                dim: false,
                button: None,
            })
            .collect(),
        Page::Carry => view
            .carried
            .iter()
            .flat_map(|(group, rows)| {
                rows.iter()
                    .filter(|(n, _)| wanted(n))
                    .map(move |(n, c)| Line {
                        text: format!("{c} {n}"),
                        under: group.clone(),
                        dim: false,
                        button: None,
                    })
            })
            .collect(),
    }
}

impl Windows {
    /// A button of the window: whether it was pressed.
    fn scribe_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        name: &str,
        label: &str,
        (enabled, lit): (bool, bool),
    ) -> bool {
        self.scribe.controls.push((name.to_owned(), r));
        self.scribe.texts.push(label.to_owned());
        kit::button_lit(p, ctx, r, label, enabled, lit)
    }

    /// The Level VIII Scrolls window over `body`.
    #[allow(clippy::too_many_lines)]
    pub(super) fn scribe_window(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, body: Rect) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let left = body.x + 10.0 * k;
        let width = body.w - 20.0 * k;
        let mut y = body.y + 4.0 * k;
        self.scribe.controls.clear();
        self.scribe.texts.clear();
        let Some(view) = self.automation.view.scribe.clone() else {
            p.text(&text, left, y, NO_CHARACTER);
            self.scribe.texts.push(NO_CHARACTER.to_owned());
            return;
        };
        // The pages, each with its count.
        let unread = view.read.iter().filter(|r| !r.known).count();
        let unknown = view.make.iter().filter(|r| !r.known).count();
        let counts = [
            if view.hide_known {
                unknown
            } else {
                view.make.len()
            },
            unread,
            view.missing.len(),
            view.carried.iter().map(|(_, r)| r.len()).sum(),
        ];
        let mut bx = left;
        for (page, count) in Page::ALL.into_iter().zip(counts) {
            let label = format!("{} ({count})", page.title());
            let bw = kit::button_label_width(p, &label) + 20.0 * k;
            let r = Rect::new(bx, y, bw, 24.0 * k);
            let name = format!("scribe tab {}", page.title());
            let lit = self.scribe.page == page;
            if self.scribe_button(p, ctx, r, &name, &label, (true, lit)) && !lit {
                self.scribe.page = page;
                self.scribe.scroll = 0.0;
            }
            bx += bw + 6.0 * k;
        }
        y += 30.0 * k;
        // Find.
        let fr = Rect::new(left, y, (260.0 * k).min(width), 22.0 * k);
        self.scribe.controls.push(("scribe find".to_owned(), fr));
        let mut find = std::mem::take(&mut self.scribe.find);
        let _ = kit::text_box(p, ctx, fr, &mut find, &mut self.typing_field, FIND_FIELD);
        if find.is_empty() && self.typing_field != FIND_FIELD {
            p.text_in(&small, fr.offset(8.0 * k, 0.0), Align::Left, FIND_HINT);
        }
        self.scribe.find = find;
        y += 28.0 * k;
        // The two options.
        let mut ox = left;
        for (name, label, on, word) in [
            (
                "scribe read after",
                READ_AFTER,
                view.read_after,
                "readafter",
            ),
            (
                "scribe hide known",
                HIDE_KNOWN,
                view.hide_known,
                "hideknown",
            ),
        ] {
            let cb = Rect::new(ox, y, 20.0 * k, 18.0 * k);
            self.scribe.controls.push((name.to_owned(), cb));
            self.scribe.texts.push(label.to_owned());
            p.text(
                &small.colour(ctx.colours.text()),
                ox + 26.0 * k,
                y + 1.0 * k,
                label,
            );
            if let Some(now) = kit::checkbox(p, ctx, cb, on) {
                self.automation_word(&["scribe", word, if now { "on" } else { "off" }]);
                if let Some(v) = self.automation.view.scribe.as_mut() {
                    if word == "readafter" {
                        v.read_after = now;
                    } else {
                        v.hide_known = now;
                    }
                }
            }
            ox += 40.0 * k + p.measure(&small, label) + 24.0 * k;
        }
        y += 26.0 * k;
        // The step running, or how the last job went.
        let stop_w = kit::button_label_width(p, "Stop") + 24.0 * k;
        if let Some(step) = &view.step {
            let sr = Rect::new(left + width - stop_w, y, stop_w, 24.0 * k);
            let line = format!("Now: {step}.");
            let fitted = p.fit(&text, &line, width - stop_w - 8.0 * k);
            p.text_in(
                &text,
                Rect::new(left, y, width - stop_w, 24.0 * k),
                Align::Left,
                &fitted,
            );
            self.scribe.texts.push(line);
            if self.scribe_button(p, ctx, sr, "scribe stop", "Stop", (true, false)) {
                self.automation_word(&["scribe", "stop"]);
            }
            y += 28.0 * k;
        } else if let Some(last) = &view.last {
            for l in p.wrap(&small, &format!("Last: {last}"), width) {
                p.text(&small, left, y, &l);
                y += 16.0 * k;
            }
            self.scribe.texts.push(format!("Last: {last}"));
            y += 4.0 * k;
        }
        // Make One of Each, or its question; Read All.
        let busy = view.step.is_some();
        match (self.scribe.page, &view.confirm) {
            (Page::Make, Some(question)) => {
                for l in p.wrap(&text, question, width).into_iter().take(4) {
                    p.text(&text, left, y, &l);
                    y += 18.0 * k;
                }
                self.scribe.texts.push(question.clone());
                let yes_w = kit::button_label_width(p, "Yes") + 36.0 * k;
                let no_w = kit::button_label_width(p, "Cancel") + 24.0 * k;
                let yr = Rect::new(left, y + 2.0 * k, yes_w, 24.0 * k);
                let nr = Rect::new(yr.right() + 8.0 * k, y + 2.0 * k, no_w, 24.0 * k);
                let mut answered = None;
                if self.scribe_button(p, ctx, yr, "scribe yes", "Yes", (true, false)) {
                    answered = Some("yes");
                }
                if self.scribe_button(p, ctx, nr, "scribe no", "Cancel", (true, false)) {
                    answered = Some("no");
                }
                if let Some(a) = answered {
                    self.automation_word(&["scribe", a]);
                    if let Some(v) = self.automation.view.scribe.as_mut() {
                        v.confirm = None;
                    }
                }
                y += 32.0 * k;
            }
            (Page::Make, None) => {
                let bw = kit::button_label_width(p, MAKE_ALL) + 24.0 * k;
                let r = Rect::new(left, y, bw, 24.0 * k);
                let can = !busy && unknown > 0;
                if self.scribe_button(p, ctx, r, "scribe make all", MAKE_ALL, (can, false)) {
                    self.automation_word(&["scribe", "make", "all"]);
                }
                y += 30.0 * k;
            }
            (Page::Read, _) => {
                let bw = kit::button_label_width(p, READ_ALL) + 24.0 * k;
                let r = Rect::new(left, y, bw, 24.0 * k);
                let can = !busy && unread > 0;
                if self.scribe_button(p, ctx, r, "scribe read all", READ_ALL, (can, false)) {
                    self.automation_word(&["scribe", "read", "all"]);
                }
                y += 30.0 * k;
            }
            _ => {}
        }
        // The list.
        let area = Rect::new(left, y, width, (body.bottom() - 6.0 * k - y).max(0.0));
        let rows = lines(&view, self.scribe.page, &self.scribe.find);
        if rows.is_empty() {
            let none = match self.scribe.page {
                Page::Make => NOTHING_TO_MAKE,
                Page::Read => NOTHING_TO_READ,
                Page::Missing => NOTHING_MISSING,
                Page::Carry => NOTHING_CARRIED,
            };
            for l in p.wrap(&small, none, width) {
                p.text(&small, left, y, &l);
                y += 16.0 * k;
            }
            self.scribe.texts.push(none.to_owned());
            return;
        }
        let row_h = 36.0 * k;
        p.list.push_clip(area);
        let offset = self.scribe.scroll;
        let button_w = kit::button_label_width(p, "Make") + 28.0 * k;
        for (n, line) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let top = area.y - offset + row_h * n as f32;
            // Only whole rows are drawn, so nothing out of sight takes a press.
            if top < area.y - 1.0 || top + row_h > area.bottom() + 1.0 {
                continue;
            }
            // Clear of the scroll bar at the right.
            let text_w = width - button_w - 24.0 * k;
            let style = if line.dim {
                text.colour(ctx.colours.dim())
            } else {
                text
            };
            let fitted = p.fit(&style, &line.text, text_w);
            p.text(&style, left, top + 2.0 * k, &fitted);
            self.scribe.texts.push(line.text.clone());
            if !line.under.is_empty() {
                let fitted = p.fit(&small, &line.under, text_w);
                p.text(&small, left + 10.0 * k, top + 20.0 * k, &fitted);
                self.scribe.texts.push(line.under.clone());
            }
            if let Some((name, caption, say)) = &line.button {
                let r = Rect::new(
                    left + width - button_w - 16.0 * k,
                    top + 5.0 * k,
                    button_w,
                    24.0 * k,
                );
                if self.scribe_button(p, ctx, r, name, caption, (true, false)) {
                    self.automation
                        .request(super::automation::AutomationRequest::Word(say.clone()));
                }
            }
        }
        p.list.pop_clip();
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        let mut scroll = self.scribe.scroll;
        kit::scroll(p, ctx, area, content, &mut scroll);
        self.scribe.scroll = scroll;
    }
}
