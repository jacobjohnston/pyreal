//! The Groups page: the player's own post, and the board with a tell to each poster.

use super::super::asks::Asks;
use super::super::shell::{ago, Card, Press, View, GOLD};
use super::super::Page;
use super::groups::{self, Board, Post, Said, LONGEST};
use super::table::{self, Column, Row, Tone};
use super::{GROUPS, GROUPS_PAGE};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;

const POST_FIELD: u32 = 0x0D58_0101;
/// The server takes one post in ten seconds.
const WAIT: f64 = 10.0;
/// A post is gone after an hour.
const STANDS: f64 = 3600.0;

/// The board, and the player's own post.
#[derive(Debug, Default)]
pub struct Groups {
    read: Option<(Board, f64)>,
    /// The post being written.
    pub draft: String,
    /// The words sent and not yet answered for.
    sent: Option<String>,
    /// The player's post since the board was read: its words and when, or `None` taken down.
    mine: Option<(Option<String>, f64)>,
    ready_at: f64,
    scroll: f32,
}

/// `text` as one line that the server keeps whole.
fn line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(LONGEST).collect()
}

impl Groups {
    pub(super) fn answered(&mut self, lines: &[String], now: f64) -> bool {
        super::take(&mut self.read, groups::read(lines), now)
    }

    /// Notes the words of a post the player typed.
    pub(super) fn typed(&mut self, text: &str) {
        let text = text.trim_start_matches(['/', '@']);
        if let Some(words) = text.strip_prefix("lfgboard post ") {
            self.sent = Some(line(words));
        }
    }

    pub(super) fn hear(&mut self, text: &str, now: f64) {
        match groups::said(text) {
            Some(Said::Posted) => {
                if let Some(words) = self.sent.take() {
                    self.mine = Some((Some(words), now));
                }
            }
            Some(Said::TakenDown | Said::NothingPosted) => self.mine = Some((None, now)),
            Some(Said::TooSoon) => {
                self.sent = None;
                self.ready_at = now + WAIT;
            }
            None => {}
        }
    }

    /// The posts as they stand at `now`, each with its age in seconds: the board as read, with
    /// what `you` posted or took down since.
    fn posts(&self, you: &str, now: f64) -> Vec<(Post, f64)> {
        let (board, read_at) = match &self.read {
            Some((b, at)) => (b.posts.as_slice(), *at),
            None => (&[][..], f64::NEG_INFINITY),
        };
        let since = self.mine.as_ref().filter(|(_, at)| *at > read_at);
        let before = board.iter().find(|p| p.name == you);
        let mut posts: Vec<(Post, f64)> = board
            .iter()
            .filter(|p| since.is_none() || p.name != you)
            .map(|p| (p.clone(), f64::from(p.minutes) * 60.0 + now - read_at))
            .collect();
        if let Some((Some(words), at)) = since {
            let post = Post {
                name: you.to_owned(),
                fellows: before.map_or(0, |b| b.fellows),
                level: before.map_or(0, |b| b.level),
                place: String::new(),
                minutes: 0,
                text: words.clone(),
            };
            posts.insert(0, (post, now - at));
        }
        posts.retain(|(_, age)| *age < STANDS);
        posts
    }

    pub(super) fn card(&self, you: &str, asks: &Asks, now: f64) -> Card {
        let card = Card {
            title: "Groups",
            mark: "icon.players",
            buttons: vec![("Open Groups", Press::Go(Page::Own(GROUPS_PAGE)))],
            ..Card::default()
        };
        let Some(at) = asks.read_at((&GROUPS, 0)) else {
            return Card {
                note: Some("Not read yet".into()),
                ..card
            };
        };
        let posts = self.posts(you, now);
        let mine = posts.iter().find(|(p, _)| p.name == you);
        // The server lists thirty posts at most, and says how many there are.
        let more = self
            .read
            .as_ref()
            .map_or(0, |(b, _)| b.total.saturating_sub(b.posts.len()));
        let n = posts.len() + more;
        let end = if n == 1 { "" } else { "s" };
        let up = |(_, age): &(Post, f64)| (format!("You posted {}", ago(*age)), String::new());
        Card {
            big: Some(format!("{n} post{end}")),
            rows: mine.map(up).into_iter().collect(),
            note: Some(format!("Updated {}", ago(now - at))),
            ..card
        }
    }

    pub(super) fn draw(
        &mut self,
        v: &mut View<'_, '_, '_>,
        you: &str,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let k = v.k();
        let now = v.now();
        let r = v.title("icon.players", "Looking for Group", r);
        let posts = self.posts(you, now);
        let mine = posts.iter().find(|(p, _)| p.name == you);

        // The player's own post.
        let field_h = 24.0 * k;
        let y = r.y;
        let mut right = r.right();
        if mine.is_some() {
            let (down, b) = table::button(v, (right, y), true, "Take Down", true, controls);
            right = b.x - 8.0 * k;
            if down {
                v.say("/lfgboard clear".to_owned());
            }
        }
        let words = line(&self.draft);
        let wait = self.ready_at - now;
        let label = if wait > 0.0 {
            format!("Post in {:.0}s", wait.ceil())
        } else {
            "Post".to_owned()
        };
        let may = wait <= 0.0 && !words.is_empty();
        let (mut post, b) = table::button(v, (right, y), true, &label, may, controls);
        let count = format!("{} of {LONGEST}", self.draft.chars().count());
        let count_w = 74.0 * k;
        let at = Rect::new(b.x - count_w - 8.0 * k, y, count_w, field_h);
        v.p.text_in(&v.st.small, at, Align::Right, &count);
        let field = Rect::new(r.x, y, at.x - 6.0 * k - r.x, field_h);
        post |= kit::text_box_holding(
            v.p,
            v.ctx,
            field,
            &mut self.draft,
            v.typing,
            POST_FIELD,
            Align::Left,
            LONGEST,
        ) && may;
        if self.draft.is_empty() && *v.typing != POST_FIELD {
            let hint = Rect::new(field.x + 8.0 * k, y, field.w - 16.0 * k, field_h);
            v.p.text_in(&v.st.dim, hint, Align::Left, "What are you looking for?");
        }
        if post {
            v.say(format!("/lfgboard post {words}"));
            self.sent = Some(words);
            self.ready_at = now + WAIT;
            self.draft.clear();
        }
        let says = match mine {
            Some((_, age)) => format!(
                "You posted {}. A post comes down after an hour or when you log off.",
                ago(*age)
            ),
            None => "A post comes down after an hour or when you log off.".to_owned(),
        };
        let y = v.para(r.x, y + field_h + 6.0 * k, r.w, &says) + 8.0 * k;

        let list = Rect::new(r.x, y, r.w, r.bottom() - y);
        if posts.is_empty() {
            let well = Rect::new(list.x, list.y, list.w, (90.0 * k).min(list.h));
            if self.read.is_some() {
                let says = "The board is empty. Post what you are looking for to start it.";
                table::empty(v, well, says);
            } else {
                kit::well(v.p, well);
                v.unread((&GROUPS, 0), well);
            }
            return;
        }
        let some = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        let rows: Vec<Row> = posts
            .iter()
            .map(|(p, age)| {
                let yours = p.name == you;
                let row = Row::of([
                    p.name.clone(),
                    some(p.level),
                    some(p.fellows),
                    p.place.clone(),
                    ago(*age),
                    p.text.clone(),
                ])
                .tone(4, Tone::Dim)
                .button((!yours).then_some("Send Tell"));
                Row { yours, ..row }
            })
            .collect();
        let columns = [
            Column("Name", 136.0, Align::Left),
            Column("Level", 40.0, Align::Right),
            Column("Fellows", 48.0, Align::Right),
            Column("Place", 92.0, Align::Left),
            Column("Posted", 114.0, Align::Left),
            Column("Looking For", 0.0, Align::Left),
        ];
        let more = self
            .read
            .as_ref()
            .filter(|(b, _)| b.total > b.posts.len())
            .map(|(b, _)| format!("The server lists 30 of its {} posts.", b.total));
        let foot = if more.is_some() { 24.0 * k } else { 0.0 };
        let list = Rect::new(list.x, list.y, list.w, list.h - foot);
        let (bottom, pressed) = table::draw(v, &columns, &rows, &mut self.scroll, controls, list);
        if let Some(more) = more {
            let style = v.st.dim.colour(GOLD);
            let at = Rect::new(r.x, bottom + 4.0 * k, r.w, 18.0 * k);
            v.cut(&style, at, Align::Left, &more);
        }
        if let Some((p, _)) = pressed.and_then(|i| posts.get(i)) {
            v.out.chat_prefill = Some(format!("/tell {}, ", p.name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn the_player_s_post_shows_from_the_server_s_word_until_the_board_is_read_again() {
        let mut g = Groups::default();
        assert!(g.answered(
            &lines(&[
                "--- Looking for group: 2 ---",
                "Mira (level 126, 58 min ago): anything",
                "Borin (level 80, 3 min ago): old words",
            ]),
            100.0
        ));
        let names = |g: &Groups, now| -> Vec<(String, String)> {
            let posts = g.posts("Borin", now).into_iter();
            posts.map(|(p, _)| (p.name, p.text)).collect()
        };
        let s = str::to_owned;
        let mira = (s("Mira"), s("anything"));
        assert_eq!(
            names(&g, 101.0),
            [mira.clone(), (s("Borin"), s("old words"))]
        );
        g.sent = Some(s("new words"));
        g.hear("One post every few seconds, please.", 102.0);
        g.hear("Posted to the looking-for-group board.", 102.5);
        assert_eq!(names(&g, 103.0)[1].1, "old words", "that one was refused");
        g.sent = Some(s("new words"));
        g.hear(
            "Posted to the looking-for-group board. @lfgboard to read it",
            104.0,
        );
        assert_eq!(names(&g, 105.0), [(s("Borin"), s("new words")), mira]);
        // Mira's comes down after its hour.
        assert_eq!(names(&g, 300.0), [(s("Borin"), s("new words"))]);
        g.hear("Your post is down.", 301.0);
        assert!(names(&g, 302.0).is_empty());
        assert!(g.answered(&lines(&["The looking-for-group board is empty."]), 400.0));
        assert!(!g.answered(&lines(&["Something else"]), 401.0));
    }

    #[test]
    fn a_post_goes_as_one_line_the_server_keeps_whole() {
        assert_eq!(line("  two\n words  "), "two words");
        assert_eq!(line(&"a".repeat(200)).chars().count(), LONGEST);
    }
}
