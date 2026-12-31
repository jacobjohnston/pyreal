//! RynthOracle's windows, in RynthSuite's look: the Oracle window and its tabs (the quest list and
//! its trackers, the wiki guide, the character, augmentations, societies, titles, cantrips, Void
//! spells, the fellowship and the search), the Quest Timers and the Void window.

mod ask;
mod character;
mod guide;
mod lists;
mod page;
mod quests;
mod small;
pub mod state;

use pyreal_client_contract::feedback::Feedback;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::chat::text_type;
use pyreal_rynth_oracle::command::Tab;
use pyreal_rynth_oracle::places::Stop;
use pyreal_rynth_oracle::time;
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::{fixed, Theme};
use pyreal_rynthai_panel::ui::Ui;

use super::lua_window::{drag_corner, draw_corner, whole};
use super::rynth_settings::{ASK_TAB, GUIDE_TAB, QUESTS_TAB, TIMERS_TAB};
use super::stats::skill_key;
use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::travel::{find, navigate_allowed, Destination};
use crate::ui::Outcome;

use character::Raise;
use page::{Page, Way};
use state::{Oracle, Pane, Panes, Want};

/// The typed boxes' keyboard ids. The nine reward boxes go on from the last.
const QUEST_SEARCH: u32 = 0x0C4D_0001;
const TITLE_SEARCH: u32 = 0x0C4D_0002;
const CANTRIP_SEARCH: u32 = 0x0C4D_0003;
const GUIDE_SEARCH: u32 = 0x0C4D_0004;
const QUESTION: u32 = 0x0C4D_0005;
const REWARD: u32 = 0x0C4D_0010;

/// How long Refresh waits for a reply before it says none came, in milliseconds.
const REPLY_WAIT: u64 = 15_000;

impl Pane {
    pub(super) const fn window(self) -> WindowId {
        match self {
            Self::Main => WindowId::RynthOracle,
            Self::Timers => WindowId::QuestTimers,
            Self::Void => WindowId::VoidTimers,
        }
    }

    /// The smallest it goes, in RynthAi pixels with its frame.
    const fn least(self) -> (f32, f32) {
        match self {
            Self::Main => (420.0, 260.0),
            Self::Timers => (220.0, 90.0),
            Self::Void => (160.0, 110.0),
        }
    }

    /// `size`, or the smallest the window goes.
    pub(super) fn at_least(self, size: (f32, f32)) -> (f32, f32) {
        let least = self.least();
        (size.0.max(least.0), size.1.max(least.1))
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// What a window keeps of its own drawing.
#[derive(Debug, Default)]
pub struct PaneView {
    resizing: Option<(f32, f32)>,
    /// The controls this frame by name, and the lines drawn, for tests.
    pub controls: Vec<(String, Rect)>,
    pub lines: Vec<String>,
}

/// The last Refresh: its tab, what it did, and what it waits for.
#[derive(Debug, Clone)]
pub struct Refreshed {
    tab: Tab,
    says: String,
    at: i64,
    at_ms: u64,
    /// The flags' revision that a reply moves on from.
    waits: Option<u32>,
}

/// RynthOracle: its state and its three windows.
#[derive(Debug, Default)]
pub struct RynthOracle {
    pub state: Oracle,
    pub panes: [PaneView; 3],
    /// `/ro` commands typed since the last frame.
    pub commands: Vec<String>,
}

impl RynthOracle {
    #[must_use]
    pub fn pane(&self, pane: Pane) -> &PaneView {
        &self.panes[pane.index()]
    }

    /// Escape shuts an open list first.
    #[must_use]
    pub const fn takes_escape(&self) -> bool {
        self.state.pages.menu.is_some()
    }

    /// A chat line the player sent: a `/myquests` of their own is read like RynthOracle's.
    pub fn typed(&mut self, text: &str, state: &GameState) {
        let command = state.server_facts().quests.command();
        if text.trim().eq_ignore_ascii_case(command) {
            self.state.flags.asked_elsewhere();
        }
    }
}

/// The pane a window is, for one of RynthOracle's.
pub(super) const fn pane_of(id: WindowId) -> Option<Pane> {
    match id {
        WindowId::RynthOracle => Some(Pane::Main),
        WindowId::QuestTimers => Some(Pane::Timers),
        WindowId::VoidTimers => Some(Pane::Void),
        _ => None,
    }
}

impl Windows {
    /// RynthOracle's frame, its windows open or not: the chat read, `/ro` carried out, windows
    /// opened and closed, and its lines sent to the chat.
    pub fn rynth_oracle_follow(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        if !self.rynthsuite {
            self.rynth_oracle.commands.clear();
            return;
        }
        let shown = Panes {
            main: self.is_open(WindowId::RynthOracle),
            timers: self.is_open(WindowId::QuestTimers),
            void: self.is_open(WindowId::VoidTimers),
        };
        let o = &mut self.rynth_oracle;
        o.state.follow(state, now, shown);
        for words in std::mem::take(&mut o.commands) {
            o.state.command(&words, state);
        }
        for w in std::mem::take(&mut o.state.wants) {
            match w {
                Want::Quests { quiet } => {
                    self.ask_quests = true;
                    self.ask_quests_shown = !quiet;
                }
                Want::Open(p) => self.open(p.window(), now),
                Want::OpenBehind(p) => self.open_behind(p.window(), now),
                Want::Close(p) => self.close(p.window()),
                Want::Settings(tab) => {
                    self.rynth_settings.show_tab(tab);
                    self.open(WindowId::RynthSettings, now);
                }
            }
        }
        for text in std::mem::take(&mut self.rynth_oracle.state.said) {
            out.requests.push(UiRequest::DisplayChatText {
                feedback: Feedback::LOCAL,
                channel: text_type::DEFAULT,
                text,
            });
        }
    }

    /// The Oracle window on `tab`, as the dashboard's Char key opens it.
    pub(super) fn show_oracle(&mut self, tab: Tab, now: f64) {
        self.rynth_oracle.state.show_tab(tab);
        self.open(WindowId::RynthOracle, now);
    }

    pub(super) fn oracle_shows(&self, tab: Tab) -> bool {
        self.is_open(WindowId::RynthOracle) && self.rynth_oracle.state.tab() == tab
    }

    /// Sends a raise, or asks before a skill is trained.
    fn oracle_raise(&mut self, raise: Raise, state: &GameState, ctx: &Ctx<'_>, out: &mut Outcome) {
        match raise {
            Raise::Skill { id, xp, cost } => {
                if !self.raising(ctx, skill_key(id), cost) {
                    out.requests.push(UiRequest::TrainSkill { skill: id, xp });
                    self.raise_wait.insert(skill_key(id), (cost, ctx.time));
                }
            }
            Raise::Train { id, credits, name } => {
                if i64::from(credits) <= state.skill_credits {
                    self.ask_to_train(id, credits, name);
                }
            }
            Raise::Stat {
                id,
                vital,
                xp,
                cost,
            } => {
                let key = (vital, id);
                if !self.raising(ctx, key, cost) {
                    out.requests.push(if vital {
                        UiRequest::TrainAttribute2nd { vital: id, xp }
                    } else {
                        UiRequest::TrainAttribute { attribute: id, xp }
                    });
                    self.raise_wait.insert(key, (cost, ctx.time));
                }
            }
        }
    }

    /// The size the player gives a window by its lower right corner, kept with the dashboard's
    /// settings once it is let go. In layout units, `k` screen pixels each.
    pub(super) fn rynth_oracle_resize(
        &mut self,
        id: WindowId,
        ctx: &mut Ctx<'_>,
        frame: &crate::ui::kit::WindowState,
        size: (f32, f32),
        default_pos: (f32, f32),
        k: f32,
    ) -> (f32, f32) {
        let Some(pane) = pane_of(id) else {
            return size;
        };
        let own = self.own_scale(id);
        let at = frame.pos.unwrap_or(default_pos);
        let held = &mut self.rynth_oracle.panes[pane.index()].resizing;
        let Some((want, let_go)) = drag_corner(ctx, held, at, size, (k, own), pane.least()) else {
            return size;
        };
        self.rynthai.state.prefs.oracle[pane.index()] = Some(whole(want));
        if let_go {
            self.rynthai.save();
        }
        (want.0 * own, want.1 * own)
    }

    /// A window's body, in RynthSuite's look at the RynthAi panel's size.
    pub(super) fn rynth_oracle_window(
        &mut self,
        id: WindowId,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
        out: &mut Outcome,
    ) {
        let Some(pane) = pane_of(id) else {
            return;
        };
        let theme = Theme::of(ctx, self.options_page.rynth_colours.custom());
        let size = self.drawn_size();
        let pressed = ctx.input.pressed[0] || ctx.input.pressed[1];
        let popped = self.is_popped(id);
        if pane == Pane::Main
            && matches!(
                self.rynth_oracle.state.tab(),
                Tab::Character | Tab::Progress
            )
        {
            self.rynth_oracle.state.pages.rates = self.session_rates(state, ctx.time);
        }
        let mut focus = self.typing_field;
        let ui = Ui::with_theme(p, &mut ctx.kit, size, theme);
        let mut page = Page::new(ui, &mut self.rynth_oracle.state, state, &mut focus, panel);
        match pane {
            Pane::Main => page.main(),
            Pane::Timers => page.timers_window(),
            Pane::Void => page.void_window(),
        }
        let (mut ui, way, raise) = page.end();
        ui.flush_text();
        let view = &mut self.rynth_oracle.panes[pane.index()];
        // A window of its own on the desktop keeps its size.
        if !popped {
            draw_corner(&mut ui, panel, theme, view.resizing.is_some());
        }
        let (controls, lines, tip) = ui.finish();
        view.controls = controls;
        view.lines = lines;
        self.typing_field = focus;
        if tip.is_some() {
            self.tip = tip;
        }
        if ctx.input.hover(&panel) && pressed {
            ctx.input.captured = true;
        }
        if let Some((way, stop)) = way {
            let says = self.oracle_way(way, &stop, state, ctx.time, out);
            self.rynth_oracle.state.pages.nav_message = says;
        }
        if let Some(raise) = raise {
            self.oracle_raise(raise, state, ctx, out);
        }
    }

    /// Goes to a place, plans the way or points at it: what to say.
    fn oracle_way(
        &mut self,
        way: Way,
        stop: &Stop,
        state: &GameState,
        now: f64,
        out: &mut Outcome,
    ) -> String {
        let to = match stop.position() {
            Some((ns, ew)) => Destination {
                name: stop.label.clone(),
                ns: f64::from(ns),
                ew: f64::from(ew),
            },
            None => match find(self.map_view.places_read(), &stop.label)
                .into_iter()
                .next()
            {
                Some(d) => d,
                None => return format!("The map has no place named {}.", stop.label),
            },
        };
        if way == Way::Arrow {
            self.waypoints.set(crate::ui::waypoint::Waypoint {
                ns: to.ns,
                ew: to.ew,
                name: Some(to.name).filter(|n| !n.is_empty()),
            });
            return "The arrow points at it.".into();
        }
        if !self.offers_navigate() || !navigate_allowed(state).0 {
            return "This server has turned navigation off.".into();
        }
        self.navigate_with(to, state, now, out, way == Way::Go);
        if way == Way::Go {
            "Navigation is planning the way and walking it."
        } else {
            "The Navigation window shows the way. Go walks it."
        }
        .into()
    }
}

impl Page<'_, '_, '_, '_> {
    /// The Oracle window: its tabs, the Refresh row and the page.
    fn main(&mut self) {
        let tab = self.o.tab();
        for t in Tab::ALL {
            if self.choice(&format!("tab {}", t.name()), t.name(), t == tab) {
                self.o.show_tab(t);
            }
        }
        if self.icon_key(
            "settings",
            Glyph::Gear,
            "Settings\nOpens RynthSuite Settings on the page for this tab.",
        ) {
            self.o.wants.push(Want::Settings(settings_of(tab)));
        }
        self.end_row();
        let line = self.t().line;
        pyreal_rynthai_panel::flat::hairline(&mut self.ui, self.body.x, self.y, self.body.w, line);
        self.gap(4.0);
        if !self.o.in_world && tab != Tab::Cantrips {
            let dim = self.t().dim;
            self.line(dim, "Log in to a character to see this page.");
            return;
        }
        self.refresh_row(tab);
        match tab {
            Tab::Quests => self.quests(),
            Tab::Guide => self.guide(),
            Tab::Titles => self.titles(),
            Tab::Cantrips => self.cantrips(),
            _ => {
                let rest = self.rest();
                self.scrolled(tab.name(), rest);
                match tab {
                    Tab::Character => self.character(),
                    Tab::Skills => self.skills(),
                    Tab::Attributes => self.attributes(),
                    Tab::Progress => self.progress(),
                    Tab::Augs => self.augs(),
                    Tab::Society => self.society(),
                    Tab::Void => self.void(),
                    Tab::Fellowship => self.fellowship(),
                    _ => self.ask(),
                }
                self.close();
            }
        }
    }

    fn refresh_row(&mut self, tab: Tab) {
        let Some(tip) = refresh_tip(tab) else {
            return;
        };
        if self.key("refresh", "Refresh", tip) {
            let (says, waits) = self.refresh(tab);
            self.o.pages.refresh = Some(Refreshed {
                tab,
                says,
                at: self.o.now,
                at_ms: self.o.now_ms,
                waits,
            });
        }
        let t = self.t();
        let (now, now_ms, revision) = (self.o.now, self.o.now_ms, self.o.flags.revision);
        let Some(r) = self.o.pages.refresh.as_mut().filter(|r| r.tab == tab) else {
            self.end_row();
            return;
        };
        let mut lead = "Refreshed";
        if let Some(was) = r.waits {
            if was == revision {
                let (color, says) = if now_ms.saturating_sub(r.at_ms) > REPLY_WAIT {
                    (
                        fixed::HP_TEXT,
                        "No reply yet. Press Refresh to ask again.".into(),
                    )
                } else {
                    (fixed::GOLD, format!("{} Waiting for the reply...", r.says))
                };
                self.say(color, &says);
                self.end_row();
                return;
            }
            // The reply came: when it did is what the row tells from here on.
            r.waits = Some(u32::MAX);
            if was != u32::MAX {
                r.at = now;
            }
            lead = "Updated";
        }
        let says = format!(
            "{lead} {}. {}",
            time::hour_minute_second(r.at, self.o.offset),
            r.says
        );
        self.say(t.dim, &says);
        self.end_row();
    }

    /// What Refresh does on a tab: what to say, and the flags' revision when a reply is to come.
    fn refresh(&mut self, tab: Tab) -> (String, Option<u32>) {
        const CHARACTER: &str = "Read your character from the game. ";
        match tab {
            Tab::Quests => self.refresh_quests(""),
            Tab::Guide => {
                let (mut says, waits) = self.refresh_quests("");
                if self.o.settings.wiki_on && !self.o.wiki_running {
                    self.o.read_wiki();
                    says.push_str(" Reading the AC Community Wiki (only pages edited since).");
                }
                (says, waits)
            }
            Tab::Augs | Tab::Society => self.refresh_quests(CHARACTER),
            Tab::Void => (
                "Dropped the spell timers that ran out. Timers on targets are learned from your casts.".into(),
                None,
            ),
            _ => {
                self.o.ask_page.rebuild();
                ("The search notes are being rebuilt.".into(), None)
            }
        }
    }

    fn refresh_quests(&mut self, before: &str) -> (String, Option<u32>) {
        let was = self.o.flags.revision;
        let asked = self.o.request();
        let f = &self.o.flags;
        let wait = f.throttle_left(self.o.now_ms);
        let (says, waits) = if asked {
            (
                "Asked the server for your quest flags (/myquests).".into(),
                Some(was),
            )
        } else if f.loading() {
            ("Your quest flags are already being read.".into(), Some(was))
        } else if wait > 0 {
            (format!("The server answers one /myquests a minute; try again in {wait}s (the flags shown are kept)."), None)
        } else {
            ("Your quest flags were asked for a moment ago; wait a few seconds before asking again.".into(), None)
        };
        (format!("{before}{says}"), waits)
    }
}

/// The tab of RynthSuite Settings with what a tab of the Oracle window goes by.
const fn settings_of(tab: Tab) -> &'static str {
    match tab {
        Tab::Guide => GUIDE_TAB,
        Tab::Ask => ASK_TAB,
        Tab::Void => TIMERS_TAB,
        _ => QUESTS_TAB,
    }
}

/// What Refresh does on a tab; `None` where the page always shows what the game has now.
const fn refresh_tip(tab: Tab) -> Option<&'static str> {
    Some(match tab {
        Tab::Quests => "Sends /myquests to the server and reads the reply.",
        Tab::Guide => "Reads your quest flags again (/myquests), and the AC Community Wiki when its feed is on.",
        Tab::Augs => "Sends /myquests for the gem timers.",
        Tab::Society => "Sends /myquests for today's ribbons and the quest timers.",
        Tab::Void => "Drops the spell timers that ran out.",
        Tab::Ask => "Makes the search notes again from the quest list and the quest guide.",
        _ => return None,
    })
}
