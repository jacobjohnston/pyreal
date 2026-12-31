//! Conquest's leaderboards: eight player boards from `/top`, a line for each row, and the arena's
//! four ladders ([`super::arena`]), as the shared page's rules.

use std::sync::LazyLock;

use regex::Regex;

use super::super::boards::{Board, Made, Rules};
use super::{arena, commas, number, re};
use crate::ui::quiet::ServerAsk;

/// Where the ladders begin among the boards.
const ARENA: usize = 8;

const fn player(name: &'static str, value: &'static [&'static str]) -> Board {
    Board {
        name,
        group: "Players",
        heading: "",
        columns: value,
        lists: "Top 25",
    }
}

const fn ladder(name: &'static str) -> Board {
    Board {
        name,
        group: "Arena",
        heading: "",
        columns: &["Points", "Matches", "Wins", "Draws", "Losses"],
        lists: "Top 10",
    }
}

/// The boards in the order of [`ASK`]'s commands. A player board's name is the server's title.
static BOARDS: [Board; 12] = [
    player("Quest Bonus", &["Quest Bonus"]),
    player("Level", &["Level"]),
    player("Enlightenment", &["Times"]),
    player("Banked Pyreals", &["Pyreals"]),
    player("Banked Luminance", &["Luminance"]),
    player("Total Augmentations", &["Total"]),
    player("Death Count", &["Deaths"]),
    player("Title Count", &["Titles"]),
    ladder("1v1"),
    ladder("2v2"),
    ladder("Free For All"),
    ladder("Tugak"),
];

/// What [`tidy`] puts between a ladder's values.
const BETWEEN: &str = " / ";

pub static RULES: Rules = Rules {
    boards: &BOARDS,
    ask: &ASK,
    heading: r"^Top \d+ Players by .+:$",
    row: concat!(
        r"^(?<rank>\d+): (?<v1>-?[\d,]+)",
        r"(?: / (?<v2>[\d,]+) / (?<v3>[\d,]+) / (?<v4>[\d,]+) / (?<v5>[\d,]+))?",
        r" - (?<name>.+?)(?<you> \(You\))?$"
    ),
    own: "",
    also: "",
    none: r"^\[TOP\] No data available for this leaderboard yet\.$",
    refused: "",
    note: "Each board can be read once a minute. On the player boards, your own rank shows under the first 25.",
    made: Made::new(),
};

pub static ASK: ServerAsk = ServerAsk {
    key: "boards",
    reads: "Reading a leaderboard",
    commands: &[
        "/top qb",
        "/top level",
        "/top enl",
        "/top bank",
        "/top lum",
        "/top augs",
        "/top deaths",
        "/top titles",
        "/arena rank 1v1",
        "/arena rank 2v2",
        "/arena rank ffa",
        "/arena rank tugak",
    ],
    aliases: &[
        ("/top enlightenment", 2),
        ("/top luminance", 4),
        ("/top aug", 5),
        ("/top augmentations", 5),
        ("/top death", 6),
        ("/top title", 7),
    ],
    // The server looks the rows up first.
    give_up: 10.0,
    rest: 60.0,
    answers: |text, which, _| answers(text, which),
};

static HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^Top \d+ Players by (.+):$"));
static ROW: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+): -?[\d,]+ - .+$"));
static WAIT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You must wait -?\d+ more second\(s\) before using (/top \w+) again\.$"));

/// Whether `text` is part of board `which`'s answer, and whether it is all of it. Rows can come
/// before their heading and do not name their board.
fn answers(text: &str, which: usize) -> Option<bool> {
    if which >= ARENA {
        let (kind, _) = arena::read(text)?;
        return ASK
            .command(which)
            .ends_with(&format!(" {kind}"))
            .then_some(true);
    }
    let text = text.trim();
    if let Some(c) = WAIT.captures(text) {
        return (ASK.typed_by(&c[1]) == Some(which)).then_some(true);
    }
    if let Some(c) = HEADER.captures(text) {
        return (&c[1] == BOARDS[which].name).then_some(false);
    }
    match text {
        "[TOP] No data available for this leaderboard yet." => Some(true),
        "..." | "[TOP] Unable to determine your rank on this leaderboard." => Some(false),
        _ => ROW.is_match(text).then_some(false),
    }
}

/// An answer's lines as the shared page reads them: by rank, and a ladder's row on one line.
#[must_use]
pub fn tidy(lines: &[String]) -> Vec<String> {
    if let [ladder] = lines {
        if let Some((kind, rows)) = arena::read(ladder) {
            let rows = rows.iter().map(|r| {
                let values = [r.points, r.matches, r.wins, r.draws, r.losses].map(commas);
                format!("{}: {} - {}", r.rank, values.join(BETWEEN), r.name)
            });
            return std::iter::once(format!("Top 10 Players by {kind}:"))
                .chain(rows)
                .collect();
        }
    }
    let mut lines: Vec<String> = lines.iter().map(|l| l.trim().to_owned()).collect();
    lines.sort_by_key(|l| ROW.captures(l).and_then(|c| number(&c[1])));
    lines
}
