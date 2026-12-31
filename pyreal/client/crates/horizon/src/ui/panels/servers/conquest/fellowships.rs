//! The fellowships `/fship list` says want members, for the finder in the Social window. A player
//! joins one by telling a member of it `xp`.

use std::sync::LazyLock;

use regex::Regex;

use super::super::finder::{Finder, Listed};
use super::re;
use crate::ui::quiet::ServerAsk;

const HEADER: &str = "[FSHIP]: Fellowships looking for members (tell any member 'xp' to join):";
const NONE: &str = "[FSHIP]: No fellowships are currently looking for members.";

static ASK: ServerAsk = ServerAsk {
    key: "fellowships",
    reads: "Reading the fellowships",
    commands: &["/fship list"],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, _| match text.trim() {
        NONE => Some(true),
        HEADER => Some(false),
        _ => row(text).map(|_| false),
    },
};

pub static FINDER: Finder = Finder {
    ask: &ASK,
    read: |lines| Some(lines.iter().filter_map(|l| row(l)).collect()),
    join: |_, player| format!("/tell {player}, xp"),
    join_does: "Tells the leader xp, which asks the server to add you.",
    by_player: true,
};

// A fellowship's name can hold anything, so the last leader on the line is the server's.
static ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*- (.+) \(Leader: ([^()]+)\) \[(\d+)/(\d+)\](?: @ (.+))?$"));

/// One fellowship's row.
fn row(text: &str) -> Option<Listed> {
    let c = ROW.captures(text.trim_end())?;
    // The server's word for a leader who is not online.
    let leader = Some(&c[2]).filter(|l| *l != "Unknown");
    Some(Listed {
        name: c[1].trim().to_owned(),
        leader: leader.unwrap_or_default().to_owned(),
        members: Some((c[3].parse().ok()?, c[4].parse().ok()?)),
        place: c.get(5).map_or("", |m| m.as_str()).to_owned(),
        ..Listed::default()
    })
}
