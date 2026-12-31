//! Dark Destiny's window: the players online, the character's fellowship and who asks to join
//! it, the character's ratings and the server's commands for a stuck client. Its fellowships are
//! read in [`fellowships`], the ratings and the players online in [`status`]. The formats are
//! those of the server's public source (sedrosken/DarkDestiny, 41e9d1ca7, 2026-12-28).

pub mod fellowships;
mod places;
pub mod status;

use pyreal_primitives::ObjectId;

use super::asks::{Asks, Key, Reading, Want};
use super::finder::{Finder, Listed};
use super::shell::{inside, Card, Press, View, GOLD, GREEN};
use super::{About, Heard, Page, Server, Watches};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;
use fellowships::{Asker, Fellowship, Joining, ListLine};
use status::{Population, Rating, Ratings};

/// Dark Destiny's id in Pyreal's list of known servers.
pub const ID: &str = "dark-destiny";

static ONLINE: ServerAsk = ServerAsk {
    key: "dark-destiny-online",
    reads: "Reading the players online",
    commands: &[status::POPULATION],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, _| status::population(text).map(|_| true),
};

static RATINGS: ServerAsk = ServerAsk {
    key: "dark-destiny-ratings",
    reads: "Reading your ratings",
    commands: &[status::RATINGS],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, _| status::ratings(text).map(|_| true),
};

static OWN_FELLOWSHIP: ServerAsk = ServerAsk {
    key: "dark-destiny-own-fellowship",
    reads: "Reading your fellowship",
    commands: &[fellowships::OWN],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, so_far| fellowships::own_line(text, so_far),
};

static FELLOWSHIPS: ServerAsk = ServerAsk {
    key: "dark-destiny-fellowships",
    reads: "Reading the fellowships",
    commands: &[fellowships::LIST],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, so_far| match fellowships::list_line(text)? {
        ListLine::Heading(n) => Some(n == 0),
        ListLine::One(_) => {
            let ListLine::Heading(n) = fellowships::list_line(so_far.first()?)? else {
                return None;
            };
            Some(so_far.len() >= n)
        }
    },
};

static FINDER: Finder = Finder {
    ask: &FELLOWSHIPS,
    read: |lines| {
        let all = fellowships::read_list(lines)?;
        Some(all.into_iter().map(listed).collect())
    },
    join: |_, player| format!("/fcmd join {player}"),
    join_does:
        "Asks to join the fellowship this player is in. Its leader has 15 seconds to answer.",
    by_player: true,
};

pub static ABOUT: About = About {
    id: ID,
    name: "Dark Destiny",
    summary: "A classic era server with companions and a world of its own.",
    show: (
        "server-window-dark-destiny",
        "Show Dark Destiny Interface",
        "Show the Dark Destiny window. Turning this off closes it and stops its requests.",
    ),
    links: &[
        ("Discord", "https://discord.gg/6N4dzAbHsx"),
        ("Project Page", "https://github.com/sedrosken/DarkDestiny"),
    ],
    rules: &[
        (
            "Accounts",
            "Two may play outside the Abandoned Mine. Any number may play inside it.",
        ),
        (
            "Extra accounts",
            "They have 30 seconds to return to the mine before they are disconnected.",
        ),
        (
            "Automation",
            "Pyreal knows of no rule on this server. Ask on Discord before you use it.",
        ),
        ("Fellowships", "Up to ten members."),
    ],
    differs: &[],
    commands: &[
        ("/sub", "", "Takes you to the Abandoned Mine."),
        (
            "/fcmd",
            "",
            "Fellowship commands: add, remove, leave, leader, players, list, join, accept, decline, allowjoin, askjoin and denyjoin.",
        ),
        ("/fcmd list", "", "Lists the fellowships in the world."),
        ("/fcmd join", "<name>", "Asks to join a player's fellowship."),
        (
            "/fcmd add",
            "<name>",
            "Adds a player to your fellowship, up to ten members.",
        ),
        ("/fcmd remove", "<name>", "Removes a player from your fellowship."),
        ("/fcmd leader", "<name>", "Makes another member the leader."),
        ("/fcmd leave", "", "Leaves your fellowship."),
        (
            "/fcmd players",
            "",
            "Lists the members of your fellowship and who may join it.",
        ),
        ("/fcmd accept", "<name>", "Lets in a player who asked to join."),
        ("/fcmd decline", "<name>", "Turns away a player who asked to join."),
        ("/fcmd askjoin", "", "The leader answers each request to join."),
        ("/fcmd allowjoin", "", "Anyone who asks may join."),
        ("/fcmd denyjoin", "", "No one who asks may join."),
        (
            "/pet",
            "",
            "Commands your summoned pet: attack, follow, stay, stop, come, status and more.",
        ),
        (
            "/dismisscompanion",
            "",
            "Dismisses the companion you have selected.",
        ),
        (
            "/resendobjs",
            "",
            "Sends nearby monsters again when you can't see them. Waits 15 seconds between uses.",
        ),
        ("/fixcast", "", "Unlocks your casting when a spell is stuck."),
        ("/fixbusy", "", "Clears an hourglass that stays."),
        (
            "/myratings",
            "",
            "Shows your ratings and what your gear and pet add.",
        ),
        ("/pop", "", "Shows how many players are online."),
        ("/listplayers", "", "Lists the players online."),
        (
            "/topxp",
            "",
            "Lists the ten characters with the most experience.",
        ),
        (
            "/xptracker",
            "",
            "Shows the experience you have earned. Add reset to start again.",
        ),
        (
            "/getinfo",
            "",
            "Shows the ids of the last thing you examined.",
        ),
        (
            "/myquests",
            "",
            "Shows your quest log. The server may have this command off.",
        ),
    ],
    // Its source holds back no command for coming soon after another.
    gap: 1.0,
    asks: &[&ONLINE, &RATINGS, &OWN_FELLOWSHIP],
    finder: Some(&FINDER),
    watches: Watches::NONE,
};

/// A number the server writes with or without thousands' commas.
fn number(text: &str) -> Option<i64> {
    text.replace(',', "").parse().ok()
}

/// How a fellowship takes new members, in words.
const fn joining_words(joining: Joining) -> &'static str {
    match joining {
        Joining::Asks => "The leader answers",
        Joining::Open => "Anyone may join",
        Joining::Closed => "Closed",
    }
}

/// The leader's choices for requests to join, and the command of each.
const CHOICES: [(Joining, &str); 3] = [
    (Joining::Asks, "/fcmd askjoin"),
    (Joining::Open, "/fcmd allowjoin"),
    (Joining::Closed, "/fcmd denyjoin"),
];

/// `f` as the Social window's finder lists it.
fn listed(f: Fellowship) -> Listed {
    let place = f.landblock.zip(f.map_middle());
    let locked = if f.locked { ", locked" } else { "" };
    Listed {
        place: place.map_or_else(String::new, |(block, at)| places::place(block, at)),
        note: format!("{}{locked}", joining_words(f.joining)),
        full: f.members >= f.most,
        members: Some((f.members, f.most)),
        name: f.name,
        leader: String::new(),
    }
}

/// How long the server makes a player wait between two `/resendobjs`, in seconds.
const RESEND_REST: f64 = 15.0;
/// How long after pressing it a line is taken as its answer.
const RESEND_ANSWER: f64 = 5.0;
/// The card buttons' numbers.
const GO_TO_MINE: u32 = 0;

/// The character's fellowship as the client knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Own {
    name: String,
    leader: ObjectId,
}

/// What Dark Destiny has said this login.
#[derive(Debug, Default)]
pub struct DarkDestiny {
    online: Option<Population>,
    ratings: Option<Ratings>,
    own: Option<Own>,
    /// Who may join the character's fellowship.
    joining: Option<Joining>,
    /// The players asking to join, and until when each can be answered.
    askers: Vec<(Asker, f64)>,
    /// When `/resendobjs` was last pressed, when it may go again, and what came of it.
    resent: Option<f64>,
    resend_from: f64,
    resend_said: Option<String>,
    /// The open list of who may join: its box and how far it is scrolled.
    open: Option<(Rect, usize)>,
    /// The controls drawn this frame by their words, for tests.
    pub controls: Vec<(String, Rect)>,
}

/// Where nothing was read for `ask` yet, how it stands.
fn unread(asks: &Asks, ask: &'static ServerAsk) -> Option<String> {
    let key: Key = (ask, 0);
    if asks.read_at(key).is_some() {
        return None;
    }
    Some(match asks.state(key) {
        Reading::Reading => "Reading".to_owned(),
        Reading::Failed(why) => why.to_owned(),
        Reading::None | Reading::At(_) => "Not read yet".to_owned(),
    })
}

impl DarkDestiny {
    /// A button that says `label` in `r`; whether it was pressed.
    fn button(&mut self, v: &mut View<'_, '_, '_>, r: Rect, label: &str, on: bool) -> bool {
        self.controls.push((label.to_owned(), r));
        kit::button(v.p, v.ctx, r, label, on)
    }

    /// Who may join the leader's fellowship and the players asking to, from `r`'s top; where
    /// they end.
    fn requests(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let now = v.now();
        let row = 28.0 * k;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of players.
        let h = 24.0 * k + 26.0 * k + row * self.askers.len() as f32;
        let card = Rect::new(r.x, r.y, r.w, h);
        kit::card(v.p, card);
        let c = inside(card, k);
        v.titled(c.x, c.y + 3.0 * k, "icon.players", "Requests to Join");
        let anchor = Rect::new(c.right() - 200.0 * k, c.y, 200.0 * k, 24.0 * k);
        let shown = self.joining.map_or("Not read yet", joining_words);
        let open = self.open.is_some();
        self.controls.push(("Who May Join".to_owned(), anchor));
        if kit::dropdown_box(v.p, v.ctx, anchor, shown, open, self.joining.is_some()) {
            self.open = (!open).then_some((anchor, 0));
        } else if let Some(o) = &mut self.open {
            o.0 = anchor;
        }
        let mut answered = None;
        let mut y = c.y + 30.0 * k;
        for (i, (asker, until)) in self.askers.clone().into_iter().enumerate() {
            let decline = Rect::new(c.right() - 84.0 * k, y, 84.0 * k, 24.0 * k);
            let accept = Rect::new(decline.x - 92.0 * k, y, 84.0 * k, 24.0 * k);
            let left = Rect::new(accept.x - 78.0 * k, y, 70.0 * k, 24.0 * k);
            let text = format!("{} (level {}) is asking to join.", asker.name, asker.level);
            let words = Rect::new(c.x, y, left.x - 8.0 * k - c.x, 24.0 * k);
            let (style, small) = (v.st.text, v.st.small.colour(GOLD));
            v.cut(&style, words, Align::Left, &text);
            let seconds = format!("{:.0}s left", (until - now).max(0.0).ceil());
            v.p.text_in(&small, left, Align::Right, &seconds);
            for (label, at, command) in [
                ("Accept", accept, "accept"),
                ("Decline", decline, "decline"),
            ] {
                if self.button(v, at, label, true) {
                    answered = Some((i, format!("/fcmd {command} {}", asker.name)));
                }
            }
            y += row;
        }
        if let Some((i, line)) = answered {
            self.askers.remove(i);
            v.say(line);
        }
        card.bottom()
    }

    /// The character's ratings, each with what gear and the pet give.
    fn ratings_card(&self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        kit::card(v.p, r);
        let c = inside(r, k);
        v.titled(c.x, c.y, "icon.swords", "Your Ratings");
        let under = Rect::new(c.x, c.y + 24.0 * k, c.w, c.h - 24.0 * k);
        let Some(ratings) = &self.ratings else {
            v.unread((&RATINGS, 0), under);
            return;
        };
        let line = 18.0 * k;
        let column = 56.0 * k;
        let (text, dim) = (v.st.text, v.st.dim);
        let columns = |v: &mut View<'_, '_, '_>, y: f32, style, words: [String; 3]| {
            for (i, word) in words.iter().rev().zip(0_u8..).map(|(w, i)| (i, w)) {
                let x = c.right() - column * f32::from(i + 1);
                v.p.text_in(style, Rect::new(x, y, column, line), Align::Right, word);
            }
        };
        let mut y = under.y;
        columns(v, y, &dim, ["Total", "Gear", "Pet"].map(str::to_owned));
        y += line;
        let rows: [(&str, Rating); 5] = [
            ("Damage", ratings.damage),
            ("Damage Resistance", ratings.damage_resist),
            ("Critical", ratings.crit),
            ("Critical Damage", ratings.crit_damage),
            ("Critical Damage Resistance", ratings.crit_damage_resist),
        ];
        for (name, has) in rows {
            let at = Rect::new(c.x, y, c.w - column * 3.0, line);
            v.cut(&dim, at, Align::Left, name);
            columns(
                v,
                y,
                &text,
                [has.total, has.gear, has.pet].map(|n| n.to_string()),
            );
            y += line;
        }
        if let Some(pet) = &ratings.pet {
            let small = v.st.small;
            let at = Rect::new(c.x, y + 2.0 * k, c.w, 16.0 * k);
            v.cut(
                &small,
                at,
                Align::Left,
                &format!("Active pet: {}", pet.name),
            );
        }
    }

    /// The server's commands for a client that shows something wrong.
    fn fixes_card(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let now = v.now();
        kit::card(v.p, r);
        let c = inside(r, k);
        v.titled(c.x, c.y, "menu.settings", "Fix a Problem");
        let wait = (self.resend_from - now).max(0.0);
        let monsters = if wait > 0.0 {
            format!("Show Missing Monsters in {:.0}s", wait.ceil())
        } else {
            "Show Missing Monsters".to_owned()
        };
        let mut y = c.y + 26.0 * k;
        for (label, on, command, does) in [
            (
                monsters.as_str(),
                wait <= 0.0,
                "/resendobjs",
                "Sends the monsters near you again when you can't see them.",
            ),
            (
                "Unlock Casting",
                true,
                "/fixcast",
                "Frees your casting when a spell has been stuck for five seconds.",
            ),
            (
                "Clear the Hourglass",
                true,
                "/fixbusy",
                "Clears an hourglass that stays after an action.",
            ),
        ] {
            let b = Rect::new(c.x, y, c.w, 24.0 * k);
            if self.button(v, b, label, on) {
                v.say(command.to_owned());
                if command == "/resendobjs" {
                    self.resent = Some(now);
                    self.resend_from = now + RESEND_REST;
                    self.resend_said = None;
                }
            }
            if v.ctx.over_quiet(&b) {
                *v.tip = Some((label.to_owned(), vec![does.to_owned()]));
            }
            y += 30.0 * k;
        }
        if let Some(said) = self.resend_said.clone() {
            let small = v.st.small.colour(GREEN);
            v.cut(&small, Rect::new(c.x, y, c.w, 16.0 * k), Align::Left, &said);
        }
    }
}

impl Server for DarkDestiny {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        if page != Page::Overview {
            return Vec::new();
        }
        let mut wants = vec![Want::new(&ONLINE), Want::new(&RATINGS)];
        if self.own.is_some() {
            wants.push(Want::new(&OWN_FELLOWSHIP));
        }
        wants
    }

    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        let (big, note) = match self.online {
            Some(Population::Online(n)) => (Some(n.to_string()), None),
            Some(Population::Off) => {
                let off = "The server has turned this command off.";
                (None, Some(off.to_owned()))
            }
            None => (None, unread(asks, &ONLINE)),
        };
        let online = Card {
            title: "Players Online",
            mark: "icon.globe",
            big,
            note,
            ..Card::default()
        };
        let mut own = Card {
            title: "Your Fellowship",
            mark: "icon.players",
            ..Card::default()
        };
        if let Some(f) = &state.fellowship_view {
            let most = state.server_facts().fellowship.max_members;
            own.big = Some(f.name.clone());
            let joining = self.joining.map(|j| joining_words(j).to_owned());
            let joining = joining.or_else(|| unread(asks, &OWN_FELLOWSHIP));
            own.rows = vec![
                (
                    "Members".to_owned(),
                    format!("{} of {most}", f.members.len()),
                ),
                (
                    "Joining".to_owned(),
                    joining.unwrap_or_else(|| "Not read yet".to_owned()),
                ),
            ];
        } else {
            let how = "You are not in a fellowship. The Social window lists those in the world.";
            own.note = Some(how.to_owned());
        }
        let mine = Card {
            title: "Abandoned Mine",
            mark: "icon.compass",
            note: Some("Any number of your accounts may play here.".to_owned()),
            buttons: vec![("Go to the Mine", Press::Own(GO_TO_MINE))],
            ..Card::default()
        };
        vec![online, own, mine]
    }

    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        if which == GO_TO_MINE {
            v.say("/sub".to_owned());
        }
    }

    fn under_cards(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        self.controls.clear();
        // A fellowship new to the page is read once: a failed ask waits for Refresh.
        let own = Want::new(&OWN_FELLOWSHIP);
        if self.own.is_some()
            && self.joining.is_none()
            && !matches!(v.asks.state(own.key()), Reading::Failed(_))
        {
            v.want(own);
        }
        let leads = self.own.as_ref().map(|o| o.leader);
        let leads = leads.is_some() && leads == v.state.player_id;
        // An open list takes the presses over it before what is under it is drawn.
        let occluders = v.ctx.input.occluders.len();
        self.open = self.open.filter(|_| leads);
        if let Some((anchor, _)) = self.open {
            if kit::dropdown_dismissed(v.p, v.ctx, anchor, CHOICES.len()) {
                self.open = None;
            } else {
                let list = kit::dropdown_list_rect(v.p, anchor, CHOICES.len());
                v.ctx.input.occluders.push(list);
            }
        }
        let gap = 10.0 * k;
        let top = if leads {
            self.requests(v, r) + gap
        } else {
            r.y
        };
        let h = 176.0 * k;
        let left = Rect::new(r.x, top, (r.w - gap) * 0.6, h);
        self.ratings_card(v, left);
        let x = left.right() + gap;
        self.fixes_card(v, Rect::new(x, top, r.right() - x, h));
        v.ctx.input.occluders.truncate(occluders);
        if let Some((anchor, mut scrolled)) = self.open {
            let names = CHOICES.map(|(j, _)| joining_words(j));
            let at = CHOICES.iter().position(|c| Some(c.0) == self.joining);
            let at = at.unwrap_or(0);
            let chosen = kit::dropdown_list(v.p, v.ctx, anchor, &names, at, &mut scrolled);
            self.open = Some((anchor, scrolled));
            if let Some(i) = chosen {
                self.open = None;
                if i != at {
                    v.say(CHOICES[i].1.to_owned());
                }
            }
        }
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        let mut lines = heard.lines.iter();
        if *heard.ask == ONLINE {
            let read = lines.find_map(|l| status::population(l));
            self.online = read.or(self.online);
            read.is_some()
        } else if *heard.ask == RATINGS {
            let read = lines.find_map(|l| status::ratings(l));
            let any = read.is_some();
            self.ratings = read.or_else(|| self.ratings.take());
            any
        } else if *heard.ask == OWN_FELLOWSHIP {
            // The fellowship's end is the client's to say.
            let read = lines.find_map(|l| fellowships::own_joining(l));
            self.joining = read.or(self.joining);
            true
        } else {
            true
        }
    }

    fn hear(&mut self, line: &str, now: f64, _asks: &mut Asks) {
        if let Some(asker) = fellowships::asker(line) {
            self.askers.retain(|(a, _)| a.name != asker.name);
            let until = now + f64::from(asker.seconds);
            self.askers.push((asker, until));
        } else if let Some(name) = fellowships::asker_done(line) {
            self.askers.retain(|(a, _)| a.name != name);
        } else if let Some(joining) = fellowships::own_joining(line) {
            self.joining = Some(joining);
        } else if self.resent.is_some_and(|t| now - t < RESEND_ANSWER) {
            if let Some(resent) = status::resent(line) {
                self.resent = None;
                match resent {
                    status::Resent::Sent(n) => {
                        self.resend_said = Some(format!("Sent again: {n}"));
                    }
                    status::Resent::Wait(seconds) => self.resend_from = now + seconds,
                }
            }
        }
    }

    fn follow(&mut self, state: &GameState, now: f64, _asks: &mut Asks) {
        self.askers.retain(|(_, until)| *until > now);
        let own = state.fellowship_view.as_ref().map(|f| Own {
            name: f.name.clone(),
            leader: f.leader,
        });
        if own.as_ref().map(|o| &o.name) != self.own.as_ref().map(|o| &o.name) {
            self.joining = None;
            self.askers.clear();
        }
        self.own = own;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_ends_with_the_line_its_heading_counts_to() {
        let list = [
            "Active fellowships (2):",
            "  Olthoi - 1/10 members, landblock 0x01C9, join: ask",
            "  Arwic Run - 10/10 members, landblock 0xC6A9, join: allow, locked",
        ];
        let own = [
            "Olthoi (2/10) - join requests: disabled",
            "  Corvane Ashmere (Leader)",
            "  Maelis Thorne",
        ];
        for (ask, lines) in [(&FELLOWSHIPS, list), (&OWN_FELLOWSHIP, own)] {
            let mut so_far: Vec<String> = Vec::new();
            let ends = lines.map(|l| {
                let end = (ask.answers)(l, 0, &so_far);
                so_far.push(l.to_owned());
                end
            });
            assert_eq!(ends, [Some(false), Some(false), Some(true)], "{}", ask.key);
            assert_eq!((ask.answers)(lines[1], 0, &[]), None, "no heading yet");
        }
        let none = "There are no active fellowships.";
        assert_eq!((FELLOWSHIPS.answers)(none, 0, &[]), Some(true));
        let none = "You are not in a fellowship.";
        assert_eq!((OWN_FELLOWSHIP.answers)(none, 0, &[]), Some(true));
    }

    #[test]
    fn a_listed_fellowship_says_where_its_leader_is_and_who_may_join() {
        let lines = [
            "Active fellowships (4):",
            "  Olthoi - 1/10 members, landblock 0x01C9, join: ask",
            "  Arwic Run - 10/10 members, landblock 0xC6A9, join: allow, locked",
            "  Far Off - 3/10 members, landblock 0xFEFE, join: deny",
            "  Lost - 2/10 members, landblock unknown, join: ask",
        ]
        .map(str::to_owned);
        let all = (FINDER.read)(&lines).expect("a list");
        let places: Vec<&str> = all.iter().map(|f| f.place.as_str()).collect();
        assert_eq!(places[0], "Abandoned Mine");
        assert!(places[1].ends_with(" Arwic"), "{places:?}");
        assert_eq!(places[2..], ["", ""], "coordinates there would be a guess");
        let notes: Vec<&str> = all.iter().map(|f| f.note.as_str()).collect();
        assert_eq!(
            notes[..3],
            ["The leader answers", "Anyone may join, locked", "Closed"]
        );
        assert_eq!(all[1].members, Some((10, 10)));
        assert!(all[1].full && !all[0].full);
        assert_eq!(
            (FINDER.join)(&all[0], "Maelis Thorne"),
            "/fcmd join Maelis Thorne"
        );
    }
}
