//! The looking-for-group board (`@lfgboard`): `--- Looking for group: 2 ---`, then a row for each
//! of the first thirty posts, `Borin (fellowship of 3, level 80, 42.1N, 33.6E, 5 min ago): text`,
//! where the fellowship and the place can be left out. A post is gone after an hour or when its
//! player leaves the world.

use std::sync::LazyLock;

use regex::Regex;

use super::re;

/// The longest post the server keeps, in characters.
pub const LONGEST: usize = 120;
/// The most rows the server lists.
const LISTED: usize = 30;

/// A post on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    pub name: String,
    /// How many are in the player's fellowship; `0` for none.
    pub fellows: u32,
    pub level: u32,
    /// Where they posted, `42.1N, 33.6E`; empty indoors.
    pub place: String,
    /// Minutes since, as of the reading.
    pub minutes: u32,
    pub text: String,
}

/// The board as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Board {
    pub posts: Vec<Post>,
    /// How many posts there are; the server lists only the first thirty.
    pub total: usize,
}

const EMPTY: &str = "The looking-for-group board is empty.";

static HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^--- Looking for group: (\d+) ---$"));
static ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^([^(]+) \((?:fellowship of (\d+), )?level (\d+)(?:, (\d+\.\d[NS], \d+\.\d[EW]))?, (\d+) min ago\): (.*)$",
    )
});

fn total(line: &str) -> Option<usize> {
    HEADER.captures(line)?[1].parse().ok()
}

/// Whether `text` is a line of the board after `so_far`, and whether the board ends there.
#[must_use]
pub fn board_line(so_far: &[String], text: &str) -> Option<bool> {
    if text.starts_with(EMPTY) {
        return Some(true);
    }
    if let Some(n) = total(text) {
        return Some(n == 0);
    }
    let n = so_far.first().and_then(|l| total(l))?;
    ROW.is_match(text).then_some(so_far.len() >= n.min(LISTED))
}

/// The board, `None` when `lines` don't hold it.
#[must_use]
pub fn read(lines: &[String]) -> Option<Board> {
    if lines.iter().any(|l| l.starts_with(EMPTY)) {
        return Some(Board::default());
    }
    let total = lines.iter().find_map(|l| total(l))?;
    let posts = lines.iter().filter_map(|l| post(l)).collect();
    Some(Board { posts, total })
}

fn post(line: &str) -> Option<Post> {
    let c = ROW.captures(line)?;
    let part = |i| c.get(i).map_or("", |m| m.as_str());
    Some(Post {
        name: c[1].to_owned(),
        fellows: part(2).parse().unwrap_or(0),
        level: c[3].parse().ok()?,
        place: part(4).to_owned(),
        minutes: c[5].parse().ok()?,
        text: c[6].to_owned(),
    })
}

/// What the server says to a post or its removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Posted,
    /// Posted again within ten seconds; nothing changed.
    TooSoon,
    TakenDown,
    NothingPosted,
}

/// The reply to `@lfgboard post` or `@lfgboard clear`.
#[must_use]
pub fn said(text: &str) -> Option<Said> {
    Some(match text {
        "One post every few seconds, please." => Said::TooSoon,
        "Your post is down." => Said::TakenDown,
        "You had nothing posted." => Said::NothingPosted,
        t if t.starts_with("Posted to the looking-for-group board.") => Said::Posted,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn the_board_reads_its_rows_with_and_without_a_fellowship_and_a_place() {
        let reply = lines(&[
            "--- Looking for group: 3 ---",
            "Borin the Bold (fellowship of 3, level 80, 42.1N, 33.6E, 5 min ago): Olthoi (north): need a healer",
            "Mira (level 126, 0 min ago): anything",
            "Sho-Li (level 20, 8.0S, 0.4W, 59 min ago): ",
        ]);
        let mut taken = Vec::new();
        for (i, l) in reply.iter().enumerate() {
            assert_eq!(board_line(&taken, l), Some(i == 3), "{l}");
            taken.push(l.clone());
        }
        let board = read(&reply).expect("a board");
        assert_eq!((board.total, board.posts.len()), (3, 3));
        assert_eq!(
            board.posts[0],
            Post {
                name: "Borin the Bold".to_owned(),
                fellows: 3,
                level: 80,
                place: "42.1N, 33.6E".to_owned(),
                minutes: 5,
                text: "Olthoi (north): need a healer".to_owned(),
            }
        );
        assert_eq!(
            (board.posts[1].fellows, board.posts[1].place.as_str()),
            (0, "")
        );
        assert_eq!(board.posts[2].place, "8.0S, 0.4W");
        assert_eq!(board.posts[2].text, "");
    }

    #[test]
    fn a_long_board_ends_at_its_thirtieth_row() {
        let mut taken = lines(&["--- Looking for group: 41 ---"]);
        let row = "Mira (level 126, 0 min ago): anything";
        taken.resize(30, row.to_owned());
        assert_eq!(board_line(&taken, row), Some(true));
        taken.pop();
        assert_eq!(board_line(&taken, row), Some(false));
    }

    #[test]
    fn an_empty_board_and_lines_that_are_not_the_board() {
        let empty = "The looking-for-group board is empty. @lfgboard post <text> to add to it.";
        assert_eq!(board_line(&[], empty), Some(true));
        assert_eq!(read(&lines(&[empty])), Some(Board::default()));
        assert_eq!(board_line(&[], "Mira (level 126, 0 min ago): hi"), None);
        assert_eq!(read(&lines(&["You are now logged in."])), None);
        assert_eq!(said("Your post is down."), Some(Said::TakenDown));
        assert_eq!(
            said("Posted to the looking-for-group board. @lfgboard to read it, @lfgboard clear to take it down."),
            Some(Said::Posted)
        );
        assert_eq!(said("You had nothing."), None);
    }
}
