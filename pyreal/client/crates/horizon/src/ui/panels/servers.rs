//! The window of each custom server Pyreal knows besides DreamWeave, one for the server the
//! session is on: an Overview, the pages the server's own module adds and a Server page
//! ([`shell`]). A module tells of its server in an [`About`] and fills its pages as a [`Server`];
//! everything of one server stays in its module, and none of it shows anywhere else.
//!
//! What a page shows is asked for quietly ([`crate::ui::quiet::ServerAsk`]) when the page opens, on
//! Refresh and after a change, never on a timer ([`asks`]); what a server pushes as the
//! character's properties is read from [`GameState::own_properties`].
//!
//! To add a page: name it in the module's [`Server::tabs`], give its asks in [`Server::wants`] and
//! draw it in [`Server::page`].

pub mod asks;
pub mod bank;
pub mod boards;
pub mod conquest;
pub mod dark_destiny;
pub mod finder;
pub mod hollowtide;
pub mod jawntide;
pub mod leaftide;
pub mod shell;

use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_primitives::ObjectId;

use super::{WindowId, Windows};
use crate::draw::Rect;
use crate::ui::appraisals::Appraisals;
use crate::ui::command_suggestions::Command;
use crate::ui::game::{ChatLine, Examined, GameState, Item};
use crate::ui::kit::Ctx;
use crate::ui::paint::Painter;
use crate::ui::plates::Longer;
use crate::ui::quiet::{Answer, Ask, ServerAsk};
use crate::ui::Outcome;
use asks::{Asks, Want};
use shell::{Card, View};

/// A server the window knows: what its Overview and Server pages say, its switch in Settings, and
/// what is read for it.
#[derive(Debug)]
pub struct About {
    /// Its id in Pyreal's list of known servers ([`GameState::server_id`]).
    pub id: &'static str,
    pub name: &'static str,
    /// The server in a sentence or two.
    pub summary: &'static str,
    /// Its Show switch: the settings file's key, its caption and what it does.
    pub show: (&'static str, &'static str, &'static str),
    /// Its pages on the web: each one's button and address.
    pub links: &'static [(&'static str, &'static str)],
    /// Its rules for players: what each is about, or empty, and the rule.
    pub rules: &'static [(&'static str, &'static str)],
    /// How it differs from the retail game: what, and how.
    pub differs: &'static [(&'static str, &'static str)],
    /// Its player commands: each one's name with its `/`, what follows it, and what it does.
    pub commands: &'static [(&'static str, &'static str, &'static str)],
    /// The shortest time between two of the window's asks, in seconds.
    pub gap: f64,
    /// Every ask its pages make: one the player types themselves is read too.
    pub asks: &'static [&'static ServerAsk],
    /// Its list of fellowships to join, which the Social window then has a finder for.
    pub finder: Option<&'static finder::Finder>,
    /// The character's properties it pushes, by number: Int, Int64 and string.
    pub watches: Watches,
}

/// Which of the character's own properties to read, by number.
#[derive(Debug, Clone, Copy, Default)]
pub struct Watches {
    pub ints: &'static [u32],
    pub int64s: &'static [u32],
    pub strings: &'static [u32],
}

impl Watches {
    pub const NONE: Self = Self {
        ints: &[],
        int64s: &[],
        strings: &[],
    };
}

/// A page's name on its tab, and its mark: one of the interface's own pieces.
#[derive(Debug, Clone, Copy)]
pub struct Tab {
    pub name: &'static str,
    pub mark: &'static str,
}

/// A page of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Overview,
    /// One of the module's own, by its place in [`Server::tabs`].
    Own(usize),
    Server,
}

/// An answer to one of a module's asks.
#[derive(Debug, Clone, Copy)]
pub struct Heard<'a> {
    pub ask: &'static ServerAsk,
    /// Which of the ask's commands.
    pub which: usize,
    /// The chat's messages, links taken out; one message may hold several lines.
    pub lines: &'a [String],
    pub now: f64,
}

/// What a server's module fills its window with. Every method but [`Self::about`] has a default
/// that adds nothing, so a module with none of them has an Overview and a Server page.
pub trait Server: std::fmt::Debug {
    fn about(&self) -> &'static About;

    /// The pages between Overview and Server, in their tabs' order.
    fn tabs(&self) -> &'static [Tab] {
        &[]
    }

    /// What `page` shows is read with: asked for when it opens and on its Refresh. A page with
    /// none has no Refresh.
    fn wants(&self, _page: Page) -> Vec<Want> {
        Vec::new()
    }

    /// Draws own page `tab` in `r`.
    fn page(&mut self, _tab: usize, _v: &mut View<'_, '_, '_>, _r: Rect) {}

    /// The Overview's cards, in reading order, three to a row.
    fn cards(&self, _state: &GameState, _asks: &Asks) -> Vec<Card> {
        Vec::new()
    }

    /// The card button [`shell::Press::Own`] numbers was pressed.
    fn pressed(&mut self, _which: u32, _v: &mut View<'_, '_, '_>) {}

    /// Draws what goes under the Overview's cards.
    fn under_cards(&mut self, _v: &mut View<'_, '_, '_>, _r: Rect) {}

    /// Reads an ask's answer, the finder's among them; `false` when it held none (a refusal),
    /// which leaves what was read before and says the answer's last line.
    fn answered(&mut self, _heard: Heard<'_>) -> bool {
        true
    }

    /// Hears a line of the server's own at `now`, asked for or not, links taken out.
    fn hear(&mut self, _line: &str, _now: f64, _asks: &mut Asks) {}

    /// How much longer the server makes the player's debuffs, for their timers.
    fn longer(&self) -> Longer {
        Longer::default()
    }

    /// Hears a line the player sent at `now`, before the server answers it.
    fn typed(&mut self, _line: &str, _now: f64, _asks: &mut Asks) {}

    /// The rows this server adds at the end of a carried item's menu: each one's number and label.
    fn item_acts(&self, _state: &GameState, _item: &Item) -> Vec<(u32, &'static str)> {
        Vec::new()
    }

    /// Row `which` of [`Self::item_acts`] was chosen on `item`: the line to send, as if typed.
    fn item_act(
        &mut self,
        _which: u32,
        _item: &Item,
        _now: f64,
        _asks: &mut Asks,
    ) -> Option<String> {
        None
    }

    /// The links this server's players write in a chat line, a player's own or the server's, its
    /// tags taken out: each one's first and last-plus-one character, and the line a click sends.
    fn chat_links(&self, _text: &str) -> Vec<(usize, usize, String)> {
        Vec::new()
    }

    /// Where the item `details` are of leads, north and east, for a line of its details.
    fn leads_to(&self, _details: &Examined) -> Option<(f64, f64)> {
        None
    }

    /// The carried items whose details the server's window reads at `now`, its Overview `shown`
    /// or not, and the one of them to assess, noted in the interface's `_book`. Asked each frame.
    fn assesses(
        &mut self,
        _state: &GameState,
        _book: &mut Appraisals,
        _shown: bool,
        _now: f64,
    ) -> (Vec<ObjectId>, Option<ObjectId>) {
        (Vec::new(), None)
    }

    /// Words to put on the player's chat line, once; nothing is sent. Asked each frame.
    fn paste(&mut self) -> Option<String> {
        None
    }

    /// Follows the character each frame, the window open or not.
    fn follow(&mut self, _state: &GameState, _now: f64, _asks: &mut Asks) {}

    /// The height in layout units of its own row by the Social window's fellowship options, in
    /// the fellowship called `_name` or in none; 0 with no row.
    fn fellowship_row_h(&self, _name: Option<&str>) -> f32 {
        0.0
    }

    /// Draws that row in `r`.
    fn fellowship_row(&mut self, _v: &mut View<'_, '_, '_>, _r: Rect) {}

    /// Whether the server itself runs the fellowship called `name`, which its members can only quit.
    fn runs_fellowship(&self, _name: &str) -> bool {
        false
    }

    /// The player wants the health of nearby creatures, each frame the character is in the world.
    fn nearby_health(&mut self, _on: bool, _now: f64, _asks: &mut Asks) {}
}

/// The servers with a window: what each says of itself, and its module made new.
type Entry = (&'static About, fn() -> Box<dyn Server>);
static ALL: [Entry; 5] = [
    (&leaftide::ABOUT, || Box::<leaftide::Leaftide>::default()),
    (&conquest::ABOUT, || Box::<conquest::Conquest>::default()),
    (&hollowtide::ABOUT, || {
        Box::<hollowtide::Hollowtide>::default()
    }),
    (&jawntide::ABOUT, || Box::<jawntide::JawnTide>::default()),
    (&dark_destiny::ABOUT, || {
        Box::<dark_destiny::DarkDestiny>::default()
    }),
];

/// Every server with a window here.
pub fn all() -> impl Iterator<Item = &'static About> {
    ALL.iter().map(|(a, _)| *a)
}

/// The server with `id` in the list of known servers, where it has a window here.
#[must_use]
pub fn about(id: Option<&str>) -> Option<&'static About> {
    all().find(|a| Some(a.id) == id)
}

/// The Show switch of each server's window, on until turned off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switches([bool; 5]);

impl Default for Switches {
    fn default() -> Self {
        Self([true; 5])
    }
}

impl Switches {
    /// Whether the server with `id` has a window here and its switch is on.
    #[must_use]
    pub fn shows(&self, id: Option<&str>) -> bool {
        all().zip(self.0).any(|(a, on)| on && Some(a.id) == id)
    }

    /// Takes a settings line; `false` when `key` is none of these switches'.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let at = all().position(|a| a.show.0 == key);
        if let Some(at) = at {
            self.0[at] = value.trim() == "true";
        }
        at.is_some()
    }

    /// The settings file's lines.
    #[must_use]
    pub fn to_text(&self) -> String {
        all()
            .zip(self.0)
            .map(|(a, on)| format!("{}={on}\n", a.show.0))
            .collect()
    }
}

/// Whether `key` is one of the Show switches'.
#[must_use]
pub fn is_switch(key: &str) -> bool {
    all().any(|a| a.show.0 == key)
}

/// The window of the server the session is on, and what that server has said this login.
#[derive(Debug, Default)]
pub struct ServerWindow {
    /// The Show switches of every server.
    pub switches: Switches,
    /// The session is on a server with a window here, in the world, and its switch is on.
    pub offered: bool,
    /// The server's module; `None` where the session is on no such server.
    server: Option<Box<dyn Server>>,
    pub page: Page,
    pub asks: Asks,
    /// The fellowships listed in the Social window.
    pub found: finder::Found,
    /// Who the readings are for.
    who: String,
    was_open: bool,
    /// The server's commands, for the chat line's suggestions.
    pub commands: Arc<Vec<Command>>,
    scroll: shell::Scrolls,
    /// The pages' tabs drawn this frame, for tests.
    pub tabs_drawn: Vec<&'static str>,
}

impl ServerWindow {
    /// The server's name, which the window, its menu entry and its key carry.
    #[must_use]
    pub fn name(&self) -> Option<&'static str> {
        self.server.as_ref().map(|s| s.about().name)
    }

    /// How much longer the server makes the player's debuffs.
    #[must_use]
    pub fn longer(&self) -> Longer {
        let server = self.server.as_ref().filter(|_| self.offered);
        server.map_or_else(Longer::default, |s| s.longer())
    }

    /// Fills the window with `server` in place of the server's own module, for tests.
    pub fn fill(&mut self, server: Box<dyn Server>) {
        self.server = Some(server);
    }

    /// Follows the session: another character or server starts anew.
    fn follow(&mut self, state: &GameState, now: f64) {
        let on = about(state.server_id.as_deref())
            .filter(|a| state.in_world && self.switches.shows(Some(a.id)));
        self.offered = on.is_some();
        let who = on.map_or_else(String::new, |a| {
            format!("{}|{}|{}", a.id, state.address, state.name)
        });
        if who != self.who {
            *self = Self {
                switches: self.switches,
                offered: self.offered,
                server: on.and_then(|a| {
                    let (_, new) = ALL.iter().find(|(b, _)| a.id == b.id)?;
                    Some(new())
                }),
                commands: Arc::new(on.map_or_else(Vec::new, |a| {
                    crate::ui::command_suggestions::of_server(a.commands)
                })),
                who,
                ..Self::default()
            };
        }
        if let Some(s) = &mut self.server {
            s.follow(state, now, &mut self.asks);
        }
    }

    /// `page` came up at `now`: what it shows is asked for.
    pub fn show(&mut self, page: Page, now: f64) {
        self.page = page;
        self.refresh(now);
    }

    /// The page shown is read again.
    fn refresh(&mut self, now: f64) {
        if let Some(s) = &self.server {
            for want in s.wants(self.page) {
                self.asks.want(want, now);
            }
        }
    }

    /// Whether the player wants the health of nearby creatures at `now`.
    pub fn nearby_health(&mut self, on: bool, now: f64) {
        if let Some(s) = &mut self.server {
            s.nearby_health(on, now, &mut self.asks);
        }
    }

    /// The height in layout units of the server's own row in the Social window, in the fellowship
    /// called `name` or in none; 0 where it has none.
    #[must_use]
    pub fn fellowship_row_h(&self, name: Option<&str>) -> f32 {
        let server = self.server.as_ref().filter(|_| self.offered);
        server.map_or(0.0, |s| s.fellowship_row_h(name))
    }

    /// Whether the server itself runs the fellowship called `name`.
    #[must_use]
    pub fn runs_fellowship(&self, name: &str) -> bool {
        let server = self.server.as_ref().filter(|_| self.offered);
        server.is_some_and(|s| s.runs_fellowship(name))
    }

    /// The next ask to send at `now`, with its command; none while another is `open`.
    pub fn next_ask(&mut self, now: f64, open: bool) -> Option<(Ask, String)> {
        let gap = self.server.as_ref()?.about().gap;
        self.asks.next(now, gap, open)
    }

    /// The player typed `text` at `now`: the ask of the window's that it makes, to be read as one.
    pub fn typed(&mut self, text: &str, now: f64) -> Option<Ask> {
        let s = self.server.as_mut()?;
        self.asks.typed(now);
        s.typed(text, now, &mut self.asks);
        let about = s.about();
        let finder = about.finder.iter().map(|f| &f.ask);
        let ask = about.asks.iter().chain(finder).find_map(|a| {
            let which = a.typed_by(text)?;
            Some(Ask::Server(a, which))
        })?;
        self.asks.sent(ask, now);
        Some(ask)
    }

    /// The rows the server adds to a carried item's menu.
    #[must_use]
    pub fn item_acts(&self, state: &GameState, item: &Item) -> Vec<(u32, &'static str)> {
        let server = self.server.as_ref().filter(|_| self.offered);
        server.map_or_else(Vec::new, |s| s.item_acts(state, item))
    }

    /// The server's row `which` was chosen on `item` at `now`: the line to send.
    pub fn item_act(&mut self, which: u32, item: &Item, now: f64) -> Option<String> {
        let s = self.server.as_mut().filter(|_| self.offered)?;
        let line = s.item_act(which, item, now, &mut self.asks)?;
        self.asks.typed(now);
        Some(line)
    }

    /// The server's links in a chat line's text, tags taken out.
    #[must_use]
    pub fn chat_links(&self, text: &str) -> Vec<(usize, usize, String)> {
        let server = self.server.as_ref().filter(|_| self.offered);
        server.map_or_else(Vec::new, |s| s.chat_links(text))
    }

    /// Where the item `details` are of leads.
    #[must_use]
    pub fn leads_to(&self, details: &Examined) -> Option<(f64, f64)> {
        let server = self.server.as_ref().filter(|_| self.offered)?;
        server.leads_to(details)
    }

    /// The carried items the server's module reads at `now`: watched, and assessed as it asks.
    pub fn assess(
        &mut self,
        state: &GameState,
        book: &mut Appraisals,
        now: f64,
        out: &mut Outcome,
    ) {
        let shown = self.was_open && self.page == Page::Overview;
        let Some(s) = self.server.as_mut().filter(|_| self.offered) else {
            return;
        };
        let (watch, ask) = s.assesses(state, book, shown, now);
        out.watch_appraisals.extend(watch);
        out.requests.extend(ask.map(UiRequest::Appraise));
    }

    /// Words the server's module puts on the player's chat line.
    pub fn paste(&mut self) -> Option<String> {
        let s = self.server.as_mut().filter(|_| self.offered)?;
        s.paste()
    }

    /// This frame's chat at `now`.
    fn hear(&mut self, lines: &[ChatLine], now: f64) {
        let Some(s) = &mut self.server else {
            return;
        };
        for line in lines
            .iter()
            .filter(|l| super::dreamweave::from_server(l.chat_type))
        {
            let text = crate::ui::hud::chat_links(&line.text).0;
            s.hear(&text, now, &mut self.asks);
        }
    }

    /// An ask ended at `now`, perhaps with no answer.
    pub fn answered(&mut self, answer: &Answer, now: f64) {
        let (Ask::Server(ask, which), Some(s)) = (answer.ask, &mut self.server) else {
            return;
        };
        let finder = s.about().finder.filter(|f| f.ask == ask);
        let lines = &answer.lines;
        // The finder's own reader says whether its list was read, whatever the module makes of it.
        let mut takes = || {
            let read = s.answered(Heard {
                ask,
                which,
                lines,
                now,
            });
            finder.map_or(read, |f| self.found.answered(f, lines))
        };
        let read = if answer.gave_up {
            Err(format!("{} did not answer.", s.about().name))
        } else if answer.lines.iter().any(|l| crate::ui::quiet::refusal(l)) {
            Err(format!("{} does not take this command.", s.about().name))
        } else if takes() {
            Ok(())
        } else {
            let last = answer.lines.last().map_or("", |l| l.trim());
            Err(format!("The server refused: {last}"))
        };
        self.asks.ended((ask, which), read, now);
    }
}

impl Windows {
    /// Whether the session is on a server with a window here and its Show switch is on.
    #[must_use]
    pub fn server_shown(&self, state: &GameState) -> bool {
        self.server_window
            .switches
            .shows(state.server_id.as_deref())
    }

    /// The server window at `now`: offered and open only on its server, while its switch is on.
    pub fn follow_server(&mut self, state: &GameState, now: f64) {
        self.server_window.follow(state, now);
        if state.in_world && !self.server_window.offered && self.is_open(WindowId::Server) {
            self.close(WindowId::Server);
        }
        // Opened, the page shown is read again.
        let open = self.is_open(WindowId::Server) && self.server_window.offered;
        if open && !self.server_window.was_open {
            self.server_window.refresh(now);
        }
        self.server_window.was_open = open;
    }

    /// The server's own row by the Social window's fellowship options, in `r`.
    pub(super) fn server_fellowship_row(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        let Some(server) = &mut self.server_window.server else {
            return;
        };
        let mut tip = None;
        let mut v = View {
            st: shell::Styles::of(ctx),
            strip: Rect::new(r.x, r.y, 0.0, 0.0),
            p,
            ctx,
            state,
            out,
            asks: &mut self.server_window.asks,
            typing: &mut self.typing_field,
            tip: &mut tip,
            go: None,
        };
        server.fellowship_row(&mut v, r);
        if tip.is_some() {
            self.tip = tip;
        }
    }

    /// This frame's chat at `now`, for the server window.
    pub fn hear_server(&mut self, state: &GameState, now: f64) {
        self.server_window.hear(&state.new_chat, now);
    }

    pub(super) fn server_panel(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        if !(state.in_world && self.server_window.offered) {
            return;
        }
        let mut tip = None;
        self.server_window
            .draw(p, ctx, state, body, &mut self.typing_field, &mut tip, out);
        if tip.is_some() {
            self.tip = tip;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::quiet::QuietAsks;

    static BOARDS: ServerAsk = ServerAsk {
        key: "boards",
        reads: "Reading a board",
        commands: &["/top level", "/top bank"],
        aliases: &[("/top lvl", 0)],
        give_up: 5.0,
        rest: 60.0,
        answers: |text, _, _| match text {
            "Top" | "1: Corvane" => Some(false),
            "You must wait." => Some(true),
            _ => None,
        },
    };
    static ABOUT: About = About {
        asks: &[&BOARDS],
        ..conquest::ABOUT
    };

    /// A module with one page of two boards, which shows the first.
    #[derive(Debug, Default)]
    struct Fake {
        rows: usize,
    }

    impl Server for Fake {
        fn about(&self) -> &'static About {
            &ABOUT
        }
        fn wants(&self, page: Page) -> Vec<Want> {
            match page {
                Page::Own(0) => vec![Want::new(&BOARDS)],
                _ => Vec::new(),
            }
        }
        fn answered(&mut self, heard: Heard<'_>) -> bool {
            self.rows += heard.lines.len();
            heard.lines[0] == "Top"
        }
    }

    fn window() -> ServerWindow {
        let state = GameState {
            in_world: true,
            server_id: Some(conquest::ID.into()),
            ..GameState::default()
        };
        let mut w = ServerWindow::default();
        w.follow(&state, 0.0);
        assert!(w.offered);
        w.server = Some(Box::<Fake>::default());
        w
    }

    fn line(text: &str) -> ChatLine {
        ChatLine {
            chat_type: 0,
            text: text.to_owned(),
            window: 0,
        }
    }

    /// Sends the next ask at `now` and answers it with `lines`; the command sent, and how many of
    /// the lines were kept out of the chat.
    fn round(w: &mut ServerWindow, now: f64, lines: &[&str]) -> Option<(String, usize)> {
        let (mut quiet, mut out) = (QuietAsks::default(), Outcome::default());
        let (ask, text) = w.next_ask(now, false)?;
        assert!(quiet.ask_as(ask, &text, now, true, &mut out));
        w.asks.sent(ask, now);
        let lines: Vec<_> = lines.iter().map(|l| line(l)).collect();
        let hidden = quiet.sort(&lines, now + 0.1).len();
        for a in quiet.finished(now + 10.0) {
            w.answered(&a, now + 1.0);
        }
        Some((text, hidden))
    }

    #[test]
    fn a_page_is_read_once_when_it_opens_and_not_again_until_its_ask_has_rested() {
        let key = (&BOARDS, 0);
        let mut w = window();
        w.show(Page::Overview, 10.0);
        assert_eq!(w.next_ask(10.0, false), None, "a page with nothing to read");
        w.show(Page::Own(0), 10.0);
        assert!(w.asks.reading(key));
        assert_eq!(w.next_ask(10.0, true), None, "another ask is open");
        let sent = round(&mut w, 10.0, &["Top", "Hello", "1: Corvane"]);
        assert_eq!(sent, Some(("/top level".to_owned(), 2)));
        assert_eq!(w.asks.read_at(key), Some(11.0));
        w.show(Page::Own(0), 40.0);
        assert_eq!(w.next_ask(40.0, false), None, "it rests a minute");
        assert!((w.asks.wait(key, 40.0) - 30.0).abs() < 0.001);
        assert_eq!(w.next_ask(500.0, false), None, "nothing goes on a timer");
        w.show(Page::Own(0), 500.0);
        assert!(w.next_ask(500.0, false).is_some());
    }

    #[test]
    fn a_refusal_and_no_answer_say_so_and_keep_what_was_read() {
        let key = (&BOARDS, 0);
        let says = |w: &ServerWindow| match w.asks.state(key) {
            asks::Reading::Failed(why) => why.to_owned(),
            other => panic!("{other:?}"),
        };
        let mut w = window();
        w.show(Page::Own(0), 0.0);
        round(&mut w, 0.0, &["Top"]);
        w.show(Page::Own(0), 100.0);
        round(&mut w, 100.0, &["You must wait."]);
        assert_eq!(says(&w), "The server refused: You must wait.");
        assert_eq!(w.asks.read_at(key), Some(1.0));
        w.show(Page::Own(0), 200.0);
        round(&mut w, 200.0, &[]);
        assert_eq!(says(&w), "Conquest did not answer.");
        w.show(Page::Own(0), 300.0);
        round(&mut w, 300.0, &["Unknown command: top"]);
        assert_eq!(says(&w), "Conquest does not take this command.");
        w.show(Page::Own(0), 400.0);
        round(&mut w, 400.0, &["Top"]);
        assert_eq!(w.asks.state(key), asks::Reading::At(401.0));
    }

    #[test]
    fn a_command_the_player_types_is_read_and_rests_its_ask() {
        let mut w = window();
        assert_eq!(w.typed("hello", 5.0), None);
        assert_eq!(w.typed("@Top  LVL", 5.0), Some(Ask::Server(&BOARDS, 0)));
        assert_eq!(w.typed("/top bank", 6.0), Some(Ask::Server(&BOARDS, 1)));
        assert!(w.asks.wait((&BOARDS, 0), 6.0) > 0.0);
        let (mut quiet, mut out) = (QuietAsks::default(), Outcome::default());
        quiet.follow(Ask::Server(&BOARDS, 1), 6.0);
        assert!(!quiet.ask(Ask::Server(&BOARDS, 1), 6.0, true, &mut out));
        assert!(quiet.sort(&[line("Top")], 6.1).is_empty(), "it stays shown");
        assert_eq!(quiet.finished(8.0)[0].lines, ["Top"]);
    }

    #[test]
    fn each_server_is_listed_once_with_words_for_its_window() {
        for a in all() {
            assert_eq!(all().filter(|b| b.id == a.id).count(), 1, "{}", a.id);
            assert_eq!(a.show.0, format!("server-window-{}", a.id));
            assert_eq!(a.show.1, format!("Show {} Interface", a.name));
            assert!(!a.summary.is_empty() && is_switch(a.show.0));
            assert!(a.commands.iter().all(|(c, ..)| c.starts_with('/')));
            assert!(a.links.iter().all(|(_, url)| url.starts_with("https://")));
        }
    }

    #[test]
    fn an_age_reads_in_words() {
        let says: Vec<_> = [3.0, 18.0, 60.0, 200.0, 7300.0].map(shell::ago).into();
        let want = [
            "just now",
            "18 seconds ago",
            "1 minute ago",
            "3 minutes ago",
            "2 hours ago",
        ];
        assert_eq!(says, want);
    }
}
