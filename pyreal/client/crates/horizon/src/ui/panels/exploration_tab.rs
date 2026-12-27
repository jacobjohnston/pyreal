//! The Journal's Exploration tab: the Exploration Markers of Dereth, which of them this character
//! has found, how far the next of Sean the Speedy's rewards is, and each marker's place and level,
//! with Show on Map and Navigate.

use super::equipment_sets::icon_button;
use super::monsters_tab::coords;
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::exploration::{Exploration, MARKERS, REWARD_EVERY};
use crate::ui::game::GameState;
use crate::ui::hud::glyphs;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::travel::{Destination, NAVIGATION};
use crate::ui::waypoint::{distance_text, Waypoint};
use crate::ui::Outcome;

/// What a found marker the list doesn't have is called.
const UNLISTED: &str = "Marker not listed";
const SHOW_ON_MAP: &str = "Show on Map";
const SHOW_SAYS: &str = "Center the map on this marker.";
const SHOW_WAY_IN_SAYS: &str = "Show the dungeon entrance for this marker on the map.";
/// The tab's foot, on what the world has said.
const NOT_READ: &str = "Earlier discoveries may be missing until Pyreal receives your quest history. Select Refresh on the Timers tab.";
const NOT_TOLD: &str = "This server does not report past discoveries. Pyreal records markers you use while playing, so earlier discoveries may be missing.";
const MEET_SEAN: &str =
    "Speak to Sean the Speedy in Holtburg before visiting markers. Discoveries count only after that conversation.";

/// Which markers are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    All,
    NotFound,
    Found,
}

/// The order they are listed in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    Nearest,
    /// The lowest first, those with no level last.
    #[default]
    Level,
    Name,
    Title,
}

/// The orders as the Sort By list shows them.
const SORTS: [(&str, Sort); 4] = [
    ("Nearest", Sort::Nearest),
    ("Level", Sort::Level),
    ("Name", Sort::Name),
    ("Title", Sort::Title),
];
const SORT_BY: &str = "Sort By";

/// The tab's own state.
#[derive(Debug, Default)]
pub struct View {
    shown: Shown,
    sort: Sort,
    /// Whether the Sort By list is open.
    pub(super) sort_open: bool,
    scroll: f32,
    /// The controls and the words drawn this frame, for tests.
    pub parts: Vec<(String, Rect)>,
}

/// A row of the tab.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: &'static str,
    /// The title its set of five earns.
    pub theme: Option<&'static str>,
    pub found: bool,
    /// Its place on the map, or its dungeon's way in; `None` where that is not known.
    pub at: Option<(f64, f64)>,
    pub in_dungeon: bool,
    /// The level for the creatures round it, 0 where none live near; `None` where not known.
    pub level: Option<u16>,
    /// How far it is, in metres.
    pub metres: Option<f64>,
}

/// The markers `shown`, in the order of `sort`, from the character's place `here`; by name where
/// how far they are is not known.
#[must_use]
pub fn rows(found: &Exploration, shown: Shown, sort: Sort, here: Option<(f64, f64)>) -> Vec<Row> {
    let row = |name, theme, found, at: Option<(f64, f64)>, in_dungeon, level| Row {
        name,
        theme,
        found,
        at,
        in_dungeon,
        level,
        metres: at
            .zip(here)
            .map(|((ns, ew), here)| Waypoint { ns, ew, name: None }.way_from(here).1),
    };
    let mut rows: Vec<Row> = MARKERS
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let dungeon = m.way_in.is_some();
            let at = Some(m.place());
            row(
                m.name,
                m.theme,
                found.is_found(i),
                at,
                dungeon,
                Some(m.level),
            )
        })
        .chain(
            found
                .unlisted
                .iter()
                .map(|u| row(UNLISTED, None, true, u.place(), u.in_dungeon, None)),
        )
        .filter(|r| match shown {
            Shown::All => true,
            Shown::NotFound => !r.found,
            Shown::Found => r.found,
        })
        .collect();
    rows.sort_by(|a, b| {
        let name = a.name.cmp(b.name);
        let metres = |r: &Row| r.metres.unwrap_or(f64::MAX);
        let near = metres(a).total_cmp(&metres(b)).then(name);
        let level = |r: &Row| r.level.filter(|l| *l > 0).unwrap_or(u16::MAX);
        match sort {
            Sort::Nearest => near,
            Sort::Level => level(a).cmp(&level(b)).then(near),
            Sort::Name => name,
            Sort::Title => (a.theme.is_none(), a.theme)
                .cmp(&(b.theme.is_none(), b.theme))
                .then(name),
        }
    });
    rows
}

/// What the tab says of the finds towards Sean the Speedy's next reward.
#[must_use]
pub fn reward_line(found: &Exploration) -> String {
    let n = found.towards_rewards();
    if found.reward_waits() {
        "Claim a reward from Sean the Speedy in Holtburg.".to_owned()
    } else if n >= 100 {
        "You have found enough markers to earn all rewards from Sean the Speedy.".to_owned()
    } else {
        let more = REWARD_EVERY - n % REWARD_EVERY;
        let markers = if more == 1 { "marker" } else { "markers" };
        format!(
            "Find {more} more {markers} to reach {} and earn the next reward from Sean the Speedy.",
            n + more
        )
    }
}

/// A row's level as its column shows it, and what its tooltip says of it; `None` where the level
/// is not known.
#[must_use]
pub fn level_words(row: &Row) -> Option<(String, String)> {
    let level = row.level?;
    Some(if level == 0 {
        (
            "-".to_owned(),
            "Few creatures live near this marker.".to_owned(),
        )
    } else {
        let place = if row.in_dungeon {
            "in this dungeon"
        } else {
            "near this marker"
        };
        (
            level.to_string(),
            format!("Most creatures {place} are level {level} or lower."),
        )
    })
}

/// What the tab's foot says: what the world has not told, or nothing.
#[must_use]
pub fn note(found: &Exploration, state: &GameState) -> Option<String> {
    let j = &state.journal;
    if !j.quests_known {
        let asks = !j.quests_refused && state.allows_feature(super::journal::QUEST_TIMERS);
        return Some(if asks { NOT_READ } else { NOT_TOLD }.to_owned());
    }
    match found.unknown() {
        0 if found.met_sean == Some(false) && found.towards_rewards() == 0 => {
            Some(MEET_SEAN.to_owned())
        }
        0 => None,
        1 => Some(
            "The server reports one additional discovery that Pyreal cannot match to a marker."
                .to_owned(),
        ),
        n => Some(format!(
            "The server reports {n} additional discoveries that Pyreal cannot match to markers."
        )),
    }
}

impl Windows {
    /// The Exploration tab's controls and words this frame.
    #[must_use]
    pub fn exploration_parts(&self) -> &[(String, Rect)] {
        &self.exploration_view.parts
    }

    /// The Exploration tab.
    pub(super) fn exploration_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let gold =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        self.exploration_view.parts.clear();
        let sort_r = Rect::new(body.right() - 134.0 * k, body.y, 130.0 * k, 24.0 * k);
        // The open Sort By list takes the presses over it before anything under it is drawn.
        let occluders = ctx.input.occluders.len();
        if self.exploration_view.sort_open {
            if kit::dropdown_dismissed(p, ctx, sort_r, SORTS.len()) {
                self.exploration_view.sort_open = false;
            } else {
                let list = kit::dropdown_list_rect(p, sort_r, SORTS.len());
                ctx.input.occluders.push(list);
            }
        }
        let strip = Rect::new(body.x, body.y, body.w, 24.0 * k);
        self.exploration_strip(p, ctx, strip, sort_r);
        // The count, and what is left to the next reward.
        let line = Rect::new(
            body.x + 8.0 * k,
            body.y + 30.0 * k,
            body.w - 16.0 * k,
            20.0 * k,
        );
        let count = format!("{} of 100 found", self.exploration.found_count());
        let w = p.measure(&gold, &count);
        p.text_in(&gold, line, Align::Left, &count);
        let rest = Rect::new(line.x + w + 14.0 * k, line.y, line.w - w - 14.0 * k, line.h);
        let reward = reward_line(&self.exploration);
        self.cut_text(p, ctx, &dim, rest, &reward);
        self.exploration_view.parts.push((count, line));
        self.exploration_view.parts.push((reward, rest));
        // The columns.
        let icon_w = 32.0 * k;
        let go_w = if self.offers_navigate() { icon_w } else { 0.0 };
        let cols = |r: Rect| {
            let go = Rect::new(r.right() - go_w - 2.0 * k, r.y, go_w, r.h);
            let show = Rect::new(go.x - icon_w - 4.0 * k, r.y, icon_w, r.h);
            let far = Rect::new(show.x - 74.0 * k, r.y, 66.0 * k, r.h);
            let at = Rect::new(far.x - 106.0 * k, r.y, 98.0 * k, r.h);
            let level = Rect::new(at.x - 56.0 * k, r.y, 48.0 * k, r.h);
            let theme = Rect::new(level.x - 138.0 * k, r.y, 130.0 * k, r.h);
            let check = Rect::new(r.x + 5.0 * k, r.y, 16.0 * k, r.h);
            let place = Rect::new(
                check.right() + 6.0 * k,
                r.y,
                theme.x - check.right() - 10.0 * k,
                r.h,
            );
            (check, place, theme, level, at, far, show, go)
        };
        let head = Rect::new(body.x, line.bottom() + 4.0 * k, body.w, 22.0 * k);
        p.fill(
            Rect::new(head.x, head.bottom(), head.w, k.max(1.0)),
            0x80B3_9555,
        );
        // The foot, as tall as its words.
        let words = note(&self.exploration, state);
        let lines = words
            .as_deref()
            .map(|t| p.wrap(&dim, t, body.w - 16.0 * k))
            .unwrap_or_default();
        let lh = p.line_height(&dim);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a line or two.
        let foot_h = if lines.is_empty() {
            0.0
        } else {
            lh * lines.len() as f32 + 8.0 * k
        };
        let list = Rect::new(
            body.x,
            head.bottom() + 2.0 * k,
            body.w,
            body.bottom() - head.bottom() - 2.0 * k - foot_h,
        );
        let mut y = list.bottom() + 6.0 * k;
        for l in lines {
            let r = Rect::new(body.x + 8.0 * k, y, body.w - 16.0 * k, lh);
            p.text_in(&dim, r, Align::Left, &l);
            self.exploration_view.parts.push((l, r));
            y += lh;
        }
        p.fill(list, 0x6010_0C08);
        // A dungeon's coordinates are not where it lies.
        let here = state.here.filter(|_| !state.in_dungeon);
        let view = &mut self.exploration_view;
        let rows = rows(&self.exploration, view.shown, view.sort, here);
        if rows.is_empty() {
            let words = if view.shown == Shown::Found {
                "No markers found yet."
            } else {
                "All markers on this list have been found."
            };
            p.text_in(&dim, list, Align::Centre, words);
        }
        let row_h = 30.0 * k;
        let scroll = kit::ScrollList::begin(p, ctx, list, rows.len(), row_h, &mut view.scroll);
        for (i, row) in rows.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h - 2.0 * k) else {
                continue;
            };
            if ctx.input.hover(&r) {
                crate::ui::pregame::list_highlight(p, r, false);
            }
            let (check, place, theme, level, at, far, show, go) = cols(r);
            if row.found {
                let side = check.w;
                let mark = Rect::new(check.x, r.y + (r.h - side) / 2.0, side, side);
                glyphs::draw(
                    p,
                    glyphs::CHECK,
                    mark,
                    super::notebook::READY_COLOUR,
                    ctx.colours.edge(),
                );
                if ctx.input.hover(&mark) {
                    self.tip = Some(("Found".to_owned(), Vec::new()));
                }
            }
            self.cut_text(
                p,
                ctx,
                if row.found { &dim } else { &name },
                place,
                row.name,
            );
            // A row scrolled partly out of the list is left out of the parts.
            let whole = r.y >= list.y && r.bottom() <= list.bottom();
            let parts = &mut self.exploration_view.parts;
            if whole {
                parts.push((row.name.to_owned(), r));
            }
            if let Some(t) = row.theme {
                self.cut_text(p, ctx, &dim, theme, t);
                if ctx.input.hover(&theme) {
                    self.tip = Some((
                        t.to_owned(),
                        vec!["Find all five markers for this title to earn it.".to_owned()],
                    ));
                }
            }
            if let Some((words, says)) = level_words(row) {
                p.text_in(&dim, level, Align::Left, &words);
                if whole {
                    self.exploration_view
                        .parts
                        .push((format!("Level {words}"), level));
                }
                if ctx.input.hover(&level) {
                    self.tip = Some(("Level".to_owned(), vec![says]));
                }
            }
            if row.in_dungeon && ctx.input.hover(&at) {
                let line = if row.at.is_some() {
                    "This marker is inside a dungeon. The coordinates indicate the dungeon entrance."
                } else {
                    "You found this marker inside a dungeon."
                };
                self.tip = Some((row.name.to_owned(), vec![line.to_owned()]));
            }
            let Some((ns, ew)) = row.at else {
                p.text_in(&dim, at, Align::Left, "In a dungeon");
                continue;
            };
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: written to a tenth.
            let written = coords(ns as f32, ew as f32);
            p.text_in(&dim, at, Align::Left, &written);
            if let Some(m) = row.metres {
                p.text_in(&dim, far, Align::Left, &distance_text(m));
            }
            let slim = |b: Rect| Rect::new(b.x, b.y + 1.0 * k, b.w, b.h - 2.0 * k);
            let show = slim(show);
            if whole {
                let parts = &mut self.exploration_view.parts;
                parts.push((SHOW_ON_MAP.to_owned(), show));
            }
            if ctx.input.hover(&show) {
                let says = if row.in_dungeon {
                    SHOW_WAY_IN_SAYS
                } else {
                    SHOW_SAYS
                };
                self.tip = Some((SHOW_ON_MAP.to_owned(), vec![says.to_owned()]));
            }
            if icon_button(p, ctx, show, "menu.map", true, false, 1.0) {
                self.show_place_on_map((ns, ew), Some(row.name.to_owned()), ctx.time);
            }
            let to = Destination {
                name: row.name.to_owned(),
                ns,
                ew,
            };
            if let Some(b) = self.navigate_button(&to, state) {
                let go = slim(go);
                if whole {
                    self.exploration_view.parts.push((b.label.to_owned(), go));
                }
                if ctx.input.hover(&go) {
                    self.tip = Some((b.label.to_owned(), vec![b.says.to_owned()]));
                }
                // Lit on the way there, where it reads Navigation.
                let lit = b.label == NAVIGATION;
                if icon_button(p, ctx, go, "icon.compass", b.enabled, lit, 1.0) {
                    self.navigate_pressed(to, state, ctx.time, out);
                }
            }
        }
        scroll.end(p, ctx);
        // Over the rows' columns, which the scrollbar narrows.
        let (_, place, theme, level, at, far, _, _) =
            cols(Rect::new(head.x, head.y, scroll.width, head.h));
        for (r, words) in [
            (place, "Marker"),
            (theme, "Title"),
            (level, "Level"),
            (at, "Location"),
            (far, "Distance"),
        ] {
            p.text_in(&dim, r, Align::Left, words);
        }
        ctx.input.occluders.truncate(occluders);
        let view = &mut self.exploration_view;
        if view.sort_open {
            let names = SORTS.map(|(n, _)| n);
            let at = SORTS.iter().position(|(_, s)| *s == view.sort).unwrap_or(0);
            if let Some(i) = kit::dropdown_list(p, ctx, sort_r, &names, at, &mut 0) {
                view.sort = SORTS[i].1;
                view.sort_open = false;
                view.scroll = 0.0;
            }
        }
    }

    /// The tab's top: which markers are listed, at the left, and their order's dropdown box over
    /// `sort_r`, at the right.
    fn exploration_strip(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        strip: Rect,
        sort_r: Rect,
    ) {
        let k = p.scale;
        let gap = 4.0 * k;
        let width = |p: &Painter<'_>, t: &str| kit::button_label_width(p, t) + 24.0 * k;
        let view = &mut self.exploration_view;
        let mut x = strip.x + gap;
        for (caption, shown) in [
            ("All", Shown::All),
            ("Not Found", Shown::NotFound),
            ("Found", Shown::Found),
        ] {
            let r = Rect::new(x, strip.y, width(p, caption), strip.h);
            let on = view.shown == shown;
            if kit::button_lit(p, ctx, r, caption, true, on) && !on {
                view.shown = shown;
                view.scroll = 0.0;
            }
            view.parts.push((caption.to_owned(), r));
            x = r.right() + gap;
        }
        let dim = TextStyle::new(Family::Body, 13.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let w = p.measure(&dim, SORT_BY);
        let label = Rect::new(sort_r.x - w - 8.0 * k, strip.y, w + 2.0, strip.h);
        p.text_in(&dim, label, Align::Left, SORT_BY);
        view.parts.push((SORT_BY.to_owned(), label));
        let shown = SORTS.iter().find(|(_, s)| *s == view.sort);
        let shown = shown.map_or("", |(n, _)| n);
        if kit::dropdown_box(p, ctx, sort_r, shown, view.sort_open, true) {
            view.sort_open = !view.sort_open;
        }
        view.parts.push((format!("Sorted by {shown}"), sort_r));
    }
}
