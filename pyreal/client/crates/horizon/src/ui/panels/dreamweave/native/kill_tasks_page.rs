//! The Quests page's Kill Tasks: the character's tasks by where they stand, each with its count,
//! its NPC and the way there.

use super::super::kill_tasks::{share, KillTasks, Task, TaskState};
use super::super::quest_search::{places, words};
use super::super::quests::{reason_words, Route};
use super::super::DreamWeave;
use super::{mark, scroll_room, span, Mark, Page, Styles, GOLD, GREEN, SEARCH_H};
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::Outcome;

/// A row's button that shows the way to its NPC, and the one that stops showing it.
pub const DIRECTIONS: &str = "Directions";
pub const STOP: &str = "Stop";
/// The button that puts the tasks back on the Activity card, while they are put away.
pub const SHOW_ON_CARD: &str = "Show on Activity Card";
const SHOW_ON_CARD_TIP: &str =
    "Lists your kill tasks in progress on the Activity card again. You put them away with a right-click.";
/// A row's button that hides its task from the Activity card, and the one that shows it again.
pub const HIDE: &str = "Hide";
pub const SHOW: &str = "Show";
const HIDE_TIP: &str =
    "Keeps this kill task off the Activity card until you take it again. Your count goes on.";
const SHOW_TIP: &str = "Lists this kill task on the Activity card again.";
/// What the line under a hidden task's name begins with.
const HIDDEN: &str = "Hidden from the Activity card";
/// The groups, in their order.
pub const GROUPS: [(&str, &[TaskState]); 5] = [
    ("Ready to Turn In", &[TaskState::Ready]),
    ("In Progress", &[TaskState::InProgress]),
    ("Not Taken Yet", &[TaskState::NotTaken]),
    ("Ready to Take Again", &[TaskState::ReadyAgain]),
    ("Turned In", &[TaskState::TurnedIn, TaskState::OnCooldown]),
];
/// A group's heading, a task's row and a line of the way, in layout units.
const HEAD: f32 = 26.0;
const ROW: f32 = 48.0;
const LEG: f32 = 17.0;
/// The row under the list with the button for the Activity card.
const CARD_ROW: f32 = 34.0;
/// How long the task just asked for stays lit.
const LIT_SECONDS: f64 = 8.0;

/// A line of the list.
enum Line<'a> {
    Head(&'static str, usize),
    /// A task, and what the search found in it that the row does not show.
    Task(&'a Task, String),
}

/// The lines of the way under `t`, each with whether it is the one the player is on.
fn way_lines(tasks: &KillTasks, t: &Task) -> Vec<(String, bool)> {
    let Some(w) = tasks.way.as_ref().filter(|w| w.id == t.id) else {
        return Vec::new();
    };
    match &w.route {
        Route::Legs { current, legs } => legs
            .iter()
            .enumerate()
            .map(|(j, leg)| {
                let on = j == usize::from(*current);
                (format!("{}. {}", j + 1, leg.label), on)
            })
            .collect(),
        Route::Pending => vec![("Calculating directions...".to_owned(), false)],
        Route::Cleared(why) => Some(reason_words(*why))
            .filter(|w| !w.is_empty())
            .map(|w| (w.to_owned(), false))
            .into_iter()
            .collect(),
        Route::Disabled => vec![(reason_words(8).to_owned(), false)],
    }
}

/// What to do next in `t`, for the line under its name.
fn about(t: &Task) -> String {
    let npc = t.npc.as_str();
    let words = match t.state {
        TaskState::Ready if !npc.is_empty() => format!("Return to {npc}"),
        TaskState::NotTaken | TaskState::ReadyAgain if !npc.is_empty() => {
            format!("Talk to {npc} to start")
        }
        TaskState::InProgress => {
            let counts = match t.counters.as_slice() {
                [one] if one.label != t.name() => one.label.clone(),
                [_] => String::new(),
                _ => t.counts().join(if t.any { " or " } else { ", " }),
            };
            match (counts.is_empty(), npc.is_empty()) {
                (false, false) => format!("{counts}  ·  {npc}"),
                (false, true) => counts,
                (true, _) => npc.to_owned(),
            }
        }
        _ => npc.to_owned(),
    };
    if words.is_empty() {
        t.text.clone()
    } else {
        words
    }
}

/// Whether the search for the words `typed` finds `t`: `None` when it does not, else what matched
/// where the row does not show it. It looks in the row, its NPC's name, what to kill and its words.
#[must_use]
pub fn found(t: &Task, typed: &[String]) -> Option<String> {
    let mut others = vec![format!("NPC: {}", t.npc)];
    others.extend(t.counts());
    others.push(t.text.clone());
    let mut fields = vec![words(&format!("{} {}", t.name(), about(t))), words(&t.npc)];
    fields.extend(
        t.counters
            .iter()
            .filter(|c| !c.label.is_empty())
            .map(|c| words(&c.label)),
    );
    fields.push(words(&t.text));
    let at = places(typed, &fields)?;
    let why = at
        .into_iter()
        .filter_map(|i| others.get(i.checked_sub(1)?).cloned());
    Some(why.collect::<Vec<_>>().join("  ·  "))
}

/// A row's tooltip.
fn row_tip(t: &Task) -> Vec<String> {
    let mut lines = t.counts();
    if t.any && lines.len() > 1 {
        lines.push("Filling one of these is enough.".to_owned());
    }
    if !t.npc.is_empty() {
        lines.push(format!("NPC: {}", t.npc));
    }
    if !t.text.is_empty() {
        lines.push(t.text.clone());
    }
    lines
}

impl DreamWeave {
    /// Whether the server has sent its kill tasks, so that they have a view.
    #[must_use]
    pub const fn has_kill_tasks(&self) -> bool {
        self.quests.kill_tasks.heard
    }

    pub(super) fn kill_tasks_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        self.kill_buttons.clear();
        let tasks = self.quests.kill_tasks.clone();
        let server_now = self.quests.server_now(pg.state.wall);
        let away = tasks.put_away && !tasks.active(server_now, 1).0.is_empty();
        let typed = self.quest_search_box(p, ctx, (r.x, r.y), pg.typing);
        let mut r = Rect::new(r.x, r.y + SEARCH_H * k, r.w, r.h - SEARCH_H * k);
        if away && pg.activity_card {
            r.h -= CARD_ROW * k;
            let w = kit::button_label_width(p, SHOW_ON_CARD) + 20.0 * k;
            let b = Rect::new(r.right() - w, r.bottom() + 8.0 * k, w, 26.0 * k);
            self.kill_buttons.push((String::new(), SHOW_ON_CARD, b));
            if ctx.over_quiet(&b) {
                self.tip = Some((SHOW_ON_CARD.to_owned(), vec![SHOW_ON_CARD_TIP.to_owned()]));
            }
            if kit::button(p, ctx, b, SHOW_ON_CARD, true) {
                self.quests.kill_tasks.put_away = false;
            }
        }
        kit::well(p, r);
        if tasks.rows.is_empty() {
            p.text_in(&st.dim, r, Align::Centre, "You have no kill tasks.");
            return;
        }
        let mut lines = Vec::new();
        for (title, states) in GROUPS {
            let of: Vec<_> = tasks
                .standing(states)
                .into_iter()
                .filter_map(|t| Some(Line::Task(t, found(t, &typed)?)))
                .collect();
            if !of.is_empty() {
                lines.push(Line::Head(title, of.len()));
                lines.extend(of);
            }
        }
        if lines.is_empty() {
            let says = "No kill tasks match your search. Try fewer words, or check the spelling.";
            p.text_in(&st.dim, r, Align::Centre, says);
            self.quest_says = vec![says.to_owned()];
            return;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of legs.
        let tall = |l: &Line<'_>| match l {
            Line::Head(..) => HEAD * k,
            Line::Task(t, _) => match way_lines(&tasks, t).len() {
                0 => ROW * k,
                n => (ROW + LEG * n as f32 + 6.0) * k,
            },
        };
        let content: f32 = lines.iter().map(&tall).sum();
        let inner = Rect::new(r.x + 4.0 * k, r.y + 4.0 * k, r.w - 8.0 * k, r.h - 8.0 * k);
        // The task just asked for is brought into view.
        if let Some((id, until)) = self.kill_lit.as_mut().filter(|(_, until)| *until <= 0.0) {
            *until = pg.now + LIT_SECONDS;
            let before = lines
                .iter()
                .take_while(|l| !matches!(l, Line::Task(t, _) if t.id == *id));
            self.kill_scroll = (before.map(&tall).sum::<f32>() - HEAD * k).max(0.0);
        }
        let offset = kit::scroll(p, ctx, inner, content, &mut self.kill_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        let mut y = inner.y - offset;
        for line in &lines {
            let h = tall(line);
            let row = Rect::new(inner.x, y, inner.w - bar, h);
            y += h;
            if row.bottom() < inner.y || row.y > inner.bottom() {
                continue;
            }
            match line {
                Line::Head(title, n) => {
                    let at = Rect::new(row.x + 6.0 * k, row.y + 4.0 * k, row.w, 20.0 * k);
                    p.text_in(&st.card, at, Align::Left, &format!("{title} ({n})"));
                }
                Line::Task(t, why) => {
                    self.kill_task_row(p, ctx, (row, inner), (t, why), pg, st, out);
                }
            }
        }
        p.list.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    fn kill_task_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        (row, inner): (Rect, Rect),
        (t, why): (&Task, &str),
        pg: &Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lit = self
            .kill_lit
            .as_ref()
            .is_some_and(|(id, until)| *id == t.id && *until > pg.now);
        let main = Rect::new(row.x, row.y, row.w, ROW * k);
        let over = ctx.over_quiet(&main) && ctx.over_quiet(&inner);
        if lit {
            p.fill(main, 0x40C8_A862);
        } else if over {
            p.fill(main, 0x20FF_FFFF);
        }
        if over {
            self.tip = Some((t.name().to_owned(), row_tip(t)));
        }
        let m = match t.state {
            TaskState::Ready | TaskState::TurnedIn => Mark::Piece("control.check"),
            TaskState::InProgress => Mark::Piece("menu.journal"),
            TaskState::OnCooldown => Mark::Piece("status.vitae"),
            _ => Mark::Piece("marker.town"),
        };
        let side = 18.0 * k;
        mark(
            p,
            m,
            Rect::new(row.x + 6.0 * k, row.y + 10.0 * k, side, side),
        );
        // From the right: its button, then its count or its time.
        let button = Rect::new(row.right() - 88.0 * k, row.y + 9.0 * k, 84.0 * k, 26.0 * k);
        let showing = self
            .quests
            .kill_tasks
            .way
            .as_ref()
            .is_some_and(|w| w.id == t.id)
            && self.quests.kill_tasks.showing_way();
        let whole = button.y >= inner.y && button.bottom() <= inner.bottom();
        if t.directions && whole {
            let label = if showing { STOP } else { DIRECTIONS };
            self.kill_buttons.push((t.id.clone(), label, button));
            if kit::button_lit(p, ctx, button, label, true, showing) {
                self.kill_way(&t.id, out);
            }
        }
        // What is under way can be hidden from the Activity card, while the card is on.
        let hides = pg.activity_card && matches!(t.state, TaskState::InProgress | TaskState::Ready);
        let hidden = hides && self.quests.kill_tasks.hidden.has(&t.id);
        let hide = Rect::new(button.x - 62.0 * k, button.y, 58.0 * k, button.h);
        if hides && whole {
            let (label, says) = if hidden {
                (SHOW, SHOW_TIP)
            } else {
                (HIDE, HIDE_TIP)
            };
            self.kill_buttons.push((t.id.clone(), label, hide));
            if ctx.over_quiet(&hide) {
                self.tip = Some((label.to_owned(), vec![says.to_owned()]));
            }
            if kit::button(p, ctx, hide, label, true) {
                self.quests.kill_tasks.set_hidden(&t.id, !hidden);
            }
        }
        let wait = self.quests.until(t.available_at, pg.state.wall);
        let (says, colour) = match (t.state, wait) {
            (TaskState::Ready, _) => ("Ready".to_owned(), GREEN),
            (TaskState::TurnedIn | TaskState::OnCooldown, Some(s)) => {
                (format!("Again in {}", span(s)), st.dim.colour)
            }
            (TaskState::InProgress, _) => (
                t.count()
                    .map_or_else(String::new, |(have, need)| format!("{have} / {need}")),
                st.card.colour,
            ),
            _ => (String::new(), st.dim.colour),
        };
        let right = if hides { hide.x } else { button.x } - 10.0 * k;
        let said = p.measure(&st.card, &says);
        let at = Rect::new(right - said, row.y + 4.0 * k, said, 18.0 * k);
        p.text_in(&st.card.colour(colour), at, Align::Left, &says);
        let x = row.x + 32.0 * k;
        let title = if hidden {
            st.card.colour(st.dim.colour)
        } else {
            st.card
        };
        let name = kit::end_ellipsis(p, &title, t.name(), at.x - x - 10.0 * k).0;
        p.text(&title, x, row.y + 4.0 * k, &name);
        let line = match about(t) {
            line if !hidden => line,
            line if line.is_empty() => HIDDEN.to_owned(),
            line => format!("{HIDDEN}  ·  {line}"),
        };
        // What the search found goes first, as a long line is cut at its end.
        let line = match (why.is_empty(), line.is_empty()) {
            (true, _) => line,
            (false, true) => why.to_owned(),
            (false, false) => format!("{why}  ·  {line}"),
        };
        let line = kit::end_ellipsis(p, &st.dim, &line, right - x).0;
        p.text(&st.dim, x, row.y + 22.0 * k, &line);
        if let (TaskState::InProgress, Some(count)) = (t.state, t.count()) {
            let bar = Rect::new(x, row.y + 40.0 * k, right - x, 4.0 * k);
            kit::gauge(p, bar, share(count), GOLD);
        }
        let mut y = row.y + ROW * k;
        for (text, on) in way_lines(&self.quests.kill_tasks, t) {
            let mut style = st.dim;
            if on {
                style.colour = GOLD;
            }
            // A place out of the list's sight is no link.
            if y >= inner.y && y + LEG * k <= inner.bottom() {
                self.linked_line(p, ctx, &style, x, y, LEG * k, &text, out);
            }
            y += LEG * k;
        }
    }
}
