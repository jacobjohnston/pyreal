//! The Activity card under the radar on DreamWeave: a World Event from its warning to its claim,
//! its town a link that sets the waypoint with Navigate under it, and the Thread the character has
//! open ([`crate::ui::activity`]), and the kill tasks in progress. A HUD layout element of its own ("activity"); the trackers
//! under the radar stand under it while it is at its own place.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::cmd::waypoint::{place_text, WaypointCommand};

use super::Hud;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::activity::{
    kill_tasks_section, metres, Kind, Section, Shown, Tone, AT_EVENT, FEATURE,
};
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::panels::dreamweave::links::{LINK, LINK_LIT, SET_WAYPOINT};
use crate::ui::panels::tracker::{card_title, panel_origin, CARD_HEAD, RULE};
use crate::ui::panels::Windows;
use crate::ui::travel::Destination;
use crate::ui::Outcome;

/// The card's width, a row's height and the room under the last row, in layout units.
const WIDTH: f32 = 250.0;
const ROW: f32 = 22.0;
const FOOT: f32 = 9.0;
/// The heights of a section's line under its title, its town, Navigate's row, a line of what the
/// server said and the bar under a row.
const ABOUT: f32 = 20.0;
const PLACE: f32 = 22.0;
const NAVIGATE: f32 = 32.0;
const SAID: f32 = 16.0;
const BAR: f32 = 6.0;
/// The room between two sections.
const GAP: f32 = 6.0;
/// The most lines of what the server said.
const SAID_LINES: usize = 3;

/// The colours of a good, a pressing and an urgent value.
const GOOD: u32 = crate::ui::panels::tracker::READY_COLOUR;
const WARN: u32 = crate::ui::panels::tracker::RUNNING_COLOUR;
const URGENT: u32 = 0xFFFF_6A5A;

/// The tooltip of a section's title.
const EVENT_TIP: &str = "Right-click to put this event away.";
const TASKS_TIP: [&str; 2] = [
    "Right-click to put your kill tasks away until you take another.",
    "To bring them back sooner, open the DreamWeave window's Quests page and choose Show on Activity Card under Kill Tasks.",
];

/// The second line of a kill task's tooltip.
const HIDE_TASK_TIP: &str =
    "Right-click to hide this one until you take it again. To show it sooner, choose Show next to it there.";

/// What the card drew this frame.
#[derive(Debug, Default)]
pub struct Drawn {
    /// The card's ground.
    pub ground: Option<Rect>,
    /// Each piece of text with where it is: titles, lines, rows as "name: value".
    pub texts: Vec<(String, Rect)>,
    /// The town's link and Navigate's button.
    pub link: Option<Rect>,
    pub navigate: Option<Rect>,
}

impl Hud {
    /// Take the frame's lines on DreamWeave, the HUD drawn or not: its Threads and World Events
    /// are followed whatever is shown, their notices and chime given only where the player has
    /// them.
    pub(crate) fn follow_activity(
        &mut self,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        out: &mut Outcome,
    ) {
        if !crate::ui::panels::dreamweave::on_dreamweave(state) {
            return;
        }
        let told = self.activity.follow(state, now);
        if self.activity_shown(state, windows).notices {
            for notice in told.notices {
                windows.tracker.notice(notice, now);
            }
            if told.chime && self.awareness.event_sound {
                out.requests.push(UiRequest::ChatAlert);
            }
        }
    }

    /// Which of the card's parts show: on DreamWeave with its interface shown, as the player
    /// chose them.
    fn activity_shown(&self, state: &GameState, windows: &Windows) -> Shown {
        let on = windows.dreamweave_shown(state) && state.allows_feature(FEATURE);
        Shown {
            card: on && self.awareness.activity_card,
            notices: on && self.awareness.event_notices,
        }
    }

    /// The card, while there is a World Event or a Thread to show; its place while the HUD is
    /// laid out. Its bottom, at its own place, is where the trackers under the radar start.
    pub(super) fn activity_card(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        windows: &mut Windows,
        editing: bool,
        out: &mut Outcome,
    ) {
        self.activity_drawn = Drawn::default();
        let k = p.scale;
        let (x, y) = panel_origin(k, p.screen);
        // Under the Navigation card while it shows.
        let y = windows
            .waypoint_card_bottom
            .map_or(y, |b| y.max(b + 8.0 * k));
        let shown = self.activity_shown(state, windows);
        let mut sections = Vec::new();
        if state.in_world {
            sections = self.activity.sections(ctx.time, state.wall, shown);
            if shown.card {
                let quests = &windows.dreamweave.quests;
                let now = quests.server_now(state.wall);
                sections.extend(kill_tasks_section(&quests.kill_tasks, now));
            }
        }
        if sections.is_empty() {
            if editing && (shown.card || shown.notices) {
                let r = Rect::new(x, y, WIDTH * k, 30.0 * k);
                crate::ui::layout::stand_in(p, r);
                windows.waypoint_card_bottom = Some(r.bottom());
            }
            return;
        }
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let inner = (WIDTH - 24.0) * k;
        // What each section says of the event, wrapped, and whether Navigate has a row.
        let laid: Vec<(Vec<String>, bool)> = sections
            .iter()
            .map(|s| {
                let said = s.said.as_ref().map_or_else(Vec::new, |said| {
                    let mut lines = p.wrap(&dim, said, inner);
                    lines.truncate(SAID_LINES);
                    lines
                });
                // Navigate while the character is not at the place already.
                let away = s.place.as_ref().and_then(|p| p.at).is_some_and(|place| {
                    state
                        .here
                        .filter(|_| !state.in_dungeon)
                        .is_none_or(|here| metres(place, here) > AT_EVENT)
                });
                let navigate = away
                    && destination(s)
                        .is_some_and(|to| windows.navigate_button(&to, state).is_some());
                (said, navigate)
            })
            .collect();
        let height: f32 = sections
            .iter()
            .zip(&laid)
            .map(|(s, (said, navigate))| section_height(s, said.len(), *navigate) + GAP)
            .sum();
        let r = Rect::new(x, y, WIDTH * k, (height - GAP + FOOT) * k);
        windows.waypoint_card_bottom = Some(r.bottom());
        kit::card(p, r);
        self.activity_drawn.ground = Some(r);
        let mut tip: Option<(String, Vec<String>)> = None;
        let mut top = r.y;
        for (section, (said, navigate)) in sections.iter().zip(laid) {
            let h = section_height(section, said.len(), navigate) * k;
            let band = Rect::new(r.x, top, r.w, h);
            let (head, tw) = card_title(p, ctx, band, &section.title);
            let title = Rect::new(head.x, head.y, tw, head.h);
            self.activity_drawn
                .texts
                .push((section.title.clone(), title));
            let event = section.kind == Kind::Event && self.activity.event.is_some();
            let tasks = section.kind == Kind::KillTasks;
            if (event || tasks) && ctx.over(&title) {
                let says: &[&str] = if tasks { &TASKS_TIP } else { &[EVENT_TIP] };
                let says = says.iter().map(|s| (*s).to_owned()).collect();
                tip = Some((section.title.clone(), says));
            }
            let mut y = top + CARD_HEAD * k;
            let mut hide = None;
            if let Some(about) = &section.about {
                let line = p.fit(&text, about, inner);
                let at = Rect::new(r.x + 12.0 * k, y, inner, ABOUT * k);
                p.text_in(&text, at, Align::Left, &line);
                // A name cut to fit is whole in its tooltip.
                if line != *about && ctx.over(&at) {
                    tip = Some((about.clone(), Vec::new()));
                }
                self.activity_drawn.texts.push((line, at));
                y += ABOUT * k;
            }
            if let Some(place) = &section.place {
                let words = place_words(place);
                let words = p.fit(&text, &words, inner);
                let w = p.measure(&text, &words);
                let at = Rect::new(r.x + 12.0 * k, y, w, PLACE * k);
                if let Some((ns, ew)) = place.at {
                    let over = ctx.over(&at);
                    let lit = if over { LINK_LIT } else { LINK };
                    p.text_in(&text.colour(lit), at, Align::Left, &words);
                    p.fill(Rect::new(at.x, at.bottom() - 3.0 * k, w, k.max(1.0)), lit);
                    if over {
                        tip = Some((
                            SET_WAYPOINT.to_owned(),
                            vec![format!("Click to set the waypoint at {words}.")],
                        ));
                        if ctx.input.clicked(&at) {
                            let answer = windows.waypoints.command(WaypointCommand::Set {
                                ns,
                                ew,
                                name: Some(waypoint_name(section)),
                            });
                            out.requests.push(UiRequest::DisplayChatText {
                                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                                channel: pyreal_client_model::chat::text_type::DEFAULT,
                                text: answer,
                            });
                        }
                    }
                    self.activity_drawn.link = Some(at);
                } else {
                    p.text_in(&text, at, Align::Left, &words);
                }
                self.activity_drawn.texts.push((words, at));
                y += PLACE * k;
            }
            if let (true, Some(to)) = (navigate, destination(section)) {
                if let Some(b) = windows.navigate_button(&to, state) {
                    let w = kit::button_label_width(p, b.label) + 20.0 * k;
                    let at = Rect::new(r.x + (r.w - w) / 2.0, y + 2.0 * k, w, 26.0 * k);
                    if ctx.over(&at) {
                        tip = Some((b.label.to_owned(), vec![b.says.to_owned()]));
                    }
                    if kit::button(p, ctx, at, b.label, b.enabled) {
                        windows.navigate_pressed(to, state, ctx.time, out);
                    }
                    self.activity_drawn.texts.push((b.label.to_owned(), at));
                    self.activity_drawn.navigate = Some(at);
                }
                y += NAVIGATE * k;
            }
            for line in said {
                let at = Rect::new(r.x + 12.0 * k, y, inner, SAID * k);
                p.text_in(&dim, at, Align::Left, &line);
                self.activity_drawn.texts.push((line, at));
                y += SAID * k;
            }
            for row in &section.rows {
                let at = Rect::new(r.x + 6.0 * k, y, r.w - 12.0 * k, ROW * k);
                let colour = match row.tone {
                    Tone::Plain => ctx.colours.text(),
                    Tone::Good => GOOD,
                    Tone::Warn => WARN,
                    Tone::Urgent => URGENT,
                };
                let style = text.colour(colour);
                let vw = p.measure(&style, &row.value);
                p.text_in(
                    &style,
                    Rect::new(at.right() - vw - 6.0 * k, at.y, vw, at.h),
                    Align::Left,
                    &row.value,
                );
                let name = p.fit(&text, &row.name, at.w - vw - 18.0 * k);
                p.text_in(
                    &text,
                    Rect::new(at.x + 6.0 * k, at.y, at.w - vw - 18.0 * k, at.h),
                    Align::Left,
                    &name,
                );
                self.activity_drawn
                    .texts
                    .push((format!("{}: {}", row.name, row.value), at));
                y += ROW * k;
                let mut whole = at;
                if let Some(share) = row.share {
                    let bar = Rect::new(at.x + 6.0 * k, y, at.w - 12.0 * k, 3.0 * k);
                    p.fill(bar, 0xC010_0C08);
                    let fill = if row.tone == Tone::Plain {
                        RULE
                    } else {
                        colour
                    };
                    p.fill(Rect::new(bar.x, bar.y, bar.w * share, bar.h), fill);
                    y += BAR * k;
                    whole.h += BAR * k;
                }
                if ctx.over(&whole) {
                    let mut says = vec![row.tip.to_owned()];
                    says.extend(row.task.as_ref().map(|_| HIDE_TASK_TIP.to_owned()));
                    tip = Some((row.name.clone(), says));
                }
                if row.task.is_some() && ctx.input.right_clicked(&whole) {
                    hide.clone_from(&row.task);
                }
            }
            // A right click on a kill task's row hides that task. Elsewhere it puts the event's
            // section away until the next event, and the kill tasks' until another is taken.
            if let Some(id) = hide {
                windows.dreamweave.quests.kill_tasks.set_hidden(&id, true);
            } else if ctx.input.right_clicked(&band) {
                match &mut self.activity.event {
                    Some(e) if event => e.hidden = true,
                    _ if tasks => windows.dreamweave.quests.kill_tasks.put_away = true,
                    _ => {}
                }
            }
            top += h + GAP * k;
        }
        if ctx.over(&r) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        if let Some((title, lines)) = tip {
            self.tip(title, lines);
        }
    }
}

/// A section's height with `said` lines of the server's words and Navigate's row or none, in
/// layout units.
fn section_height(section: &Section, said: usize, navigate: bool) -> f32 {
    let flag = |on: bool, h: f32| if on { h } else { 0.0 };
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of rows.
    let lines = said as f32 * SAID + section.rows.len() as f32 * ROW;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of rows.
    let bars = section.rows.iter().filter(|r| r.share.is_some()).count() as f32 * BAR;
    CARD_HEAD
        + flag(section.about.is_some(), ABOUT)
        + flag(section.place.is_some(), PLACE)
        + flag(navigate, NAVIGATE)
        + lines
        + bars
}

/// A place as the card writes it: "Shoushi, 33.4S 72.6E", or "18 clicks from Shoushi" with no
/// coordinates.
fn place_words(place: &crate::ui::activity::Place) -> String {
    let town = &place.town;
    match (place.at.map(|(ns, ew)| place_text(ns, ew)), place.clicks) {
        (Some(at), _) if town.is_empty() => at,
        (Some(at), _) => format!("{town}, {at}"),
        (None, Some(1)) => format!("1 click from {town}"),
        (None, Some(n)) => format!("{n} clicks from {town}"),
        (None, None) => town.clone(),
    }
}

/// What the waypoint set from a section is called: "World Event at Shoushi", or "near Shoushi"
/// some way from it.
fn waypoint_name(section: &Section) -> String {
    match section.place.as_ref().filter(|p| !p.town.is_empty()) {
        Some(place) => {
            let by = if place.clicks.is_some() { "near" } else { "at" };
            format!("{} {by} {}", section.title, place.town)
        }
        None => section.title.clone(),
    }
}

/// Where Navigate goes for a section with a place.
fn destination(section: &Section) -> Option<Destination> {
    let (ns, ew) = section.place.as_ref()?.at?;
    Some(Destination {
        name: waypoint_name(section),
        ns,
        ew,
    })
}
