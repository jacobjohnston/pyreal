//! Another player's shop in the game: the buyer's side of the shop window between two Pyreal
//! clients ([`Browsing`]), and the window's compact lines it hides from chat.

use std::time::Duration;

use pyreal_automation::shop::window::{self, Browse, Kind, Row, Stage};
use pyreal_client_runtime::frame_hook::HookFrame;

/// The chat line types of a tell to the character and one the character sent.
const TELL: u8 = 3;
const TELL_SENT: u8 = 4;

/// A tell to the character from a chat line's text: `Name tells you, "words"`, the name in the
/// clickable form when the server gave the teller's id. Who, and the words.
fn tell_of(body: &str) -> Option<(String, String)> {
    const SAYS: &str = " tells you, \"";
    let body = body.trim_end_matches('\n');
    let (from, rest) = if let Some(rest) = body.strip_prefix("<Tell:IIDString:") {
        let (_, rest) = rest.split_once(':')?;
        let (_, rest) = rest.split_once('>')?;
        let (name, rest) = rest.split_once("<\\Tell>")?;
        (name.to_owned(), rest.strip_prefix(SAYS)?)
    } else {
        let at = body.find(SAYS)?;
        (body[..at].to_owned(), &body[at + SAYS.len()..])
    };
    let text = rest.strip_suffix('"')?;
    Some((from.trim().to_owned(), text.to_owned()))
}

/// Whether `name` is a character's name a tell can go to: letters, spaces, apostrophes and
/// hyphens (an admin's leading `+` too), as the game allows them, so a tell line can carry nothing
/// else.
#[must_use]
pub fn tellable(name: &str) -> bool {
    let n = name.strip_prefix('+').unwrap_or(name);
    !n.is_empty()
        && n.chars().count() <= 32
        && n.chars().next().is_some_and(char::is_alphabetic)
        && n.chars()
            .all(|c| c.is_alphabetic() || c == ' ' || c == '\'' || c == '-')
        && !n.contains("  ")
}

/// A player's name as the window keys it.
fn key(name: &str) -> String {
    name.trim().trim_start_matches('+').to_lowercase()
}

/// The text of a tell the character sent, from its chat line: `You tell Name, "words"`.
fn sent_text(body: &str) -> Option<&str> {
    let rest = body.trim_end_matches('\n').strip_prefix("You tell ")?;
    let (_, words) = rest.split_once(", \"")?;
    words.strip_suffix('"')
}

/// The chat lines of this frame to hide: the window's compact lines from the shop it browses
/// (`browsing`) and its own lines to it. A Trade Shop's price sheet stays in chat.
#[must_use]
pub fn hidden(frame: &HookFrame<'_>, browsing: Option<&str>) -> Vec<usize> {
    let Some(b) = browsing else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, l) in frame.chat.iter().enumerate() {
        let hide = match l.ty {
            TELL => tell_of(&l.body)
                .is_some_and(|(from, text)| window::is_window_line(&text) && key(b) == key(&from)),
            TELL_SENT => sent_text(&l.body).is_some_and(window::is_window_line),
            _ => false,
        };
        if hide {
            out.push(i);
        }
    }
    out
}

/// The buyer's side of a shop window: which shop, and the window's own state, driven each frame.
#[derive(Debug, Clone)]
pub struct Browsing {
    pub browse: Browse,
    /// When the window last moved on (frame time), for the window's clock.
    pub opened_at: f64,
}

impl Browsing {
    /// The window opened on `shop` at frame time `now`.
    #[must_use]
    pub fn open(shop: &str, now: f64) -> Self {
        Self {
            browse: Browse::open(shop, Duration::ZERO),
            opened_at: now,
        }
    }

    fn clock(&self, now: f64) -> Duration {
        Duration::from_secs_f64((now - self.opened_at).max(0.0))
    }

    /// This frame's tells read; the next line to send the shop, when one is due.
    pub fn step(&mut self, frame: &HookFrame<'_>) -> Option<String> {
        let now = self.clock(frame.local_time);
        for l in frame.chat.iter().filter(|l| l.ty == TELL) {
            if let Some((from, text)) = tell_of(&l.body) {
                self.browse.hear(&from, &text, now);
            }
        }
        self.browse.tick(now);
        self.browse
            .take_line(now)
            .map(|text| format!("/t {}, {text}", self.browse.shop))
    }

    /// What the buyer's window shows.
    #[must_use]
    pub fn view(&self) -> ShopWindowView {
        ShopWindowView {
            shop: self.browse.shop.clone(),
            stage: self.browse.stage,
            rows: self.browse.rows(),
            pages: self.browse.pages,
            pages_in: self.browse.pages_in(),
            kind: self.browse.kind,
            more: self.browse.more,
        }
    }
}

/// What the buyer's Shop window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopWindowView {
    pub shop: String,
    pub stage: Stage,
    pub rows: Vec<Row>,
    pub pages: u32,
    pub pages_in: u32,
    /// A Pyreal shop, or a Trade Shop read by its price sheet.
    pub kind: Kind,
    /// A Trade Shop's listings past its sheet's last line.
    pub more: u32,
}

#[cfg(test)]
mod tests {
    use super::{key, sent_text, tell_of};

    #[test]
    fn the_window_lines_sent_and_told_are_read_apart_from_other_tells() {
        assert_eq!(
            sent_text("You tell Mira, \"[PS1] abc 1/1 1/1 -\""),
            Some("[PS1] abc 1/1 1/1 -")
        );
        assert_eq!(sent_text("Mira tells you, \"x\""), None);
        assert_eq!(
            tell_of("<Tell:IIDString:1342177281:+Mira>+Mira<\\Tell> tells you, \"hi\""),
            Some(("+Mira".to_owned(), "hi".to_owned()))
        );
        assert_eq!(key("+Mira"), key("mira"));
    }
}
