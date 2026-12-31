//! The fellowships nearby, from `/fship list`, which the Social window's finder shows, and the
//! fellowship the server itself runs in some areas: whether the character joins it by itself, from
//! `/autofellow`, and whether it is in one.

use std::sync::LazyLock;

use regex::Regex;

use super::re;
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::asks::{Reading, Want};
use crate::ui::panels::servers::finder::{Finder, Listed};
use crate::ui::panels::servers::shell::View;
use crate::ui::quiet::ServerAsk;

/// Lists the fellowships nearby.
static LIST_ASK: ServerAsk = ServerAsk {
    key: "fship",
    reads: "Listing the fellowships in your area",
    commands: &["/fship list"],
    aliases: &[],
    give_up: 10.0,
    rest: 10.0,
    answers: |text, _, so_far| {
        let line = text.trim_end();
        if so_far.is_empty() {
            return match line {
                HEADER | NONE => Some(false),
                _ => WAIT.is_match(line).then_some(true),
            };
        }
        if line == RULE {
            return Some(true);
        }
        row(line).map(|_| false)
    },
};

/// Asks whether the character joins an area's own fellowship by itself.
pub static AREA_ASK: ServerAsk = ServerAsk {
    key: "autofellow",
    reads: "Reading your area fellowship",
    commands: &["/autofellow"],
    aliases: &[],
    give_up: 10.0,
    rest: 10.0,
    answers: |text, _, _| AREA.is_match(text.trim_end()).then_some(true),
};

/// The fellowships nearby in the Social window. A player asks a leader to let them in with a tell.
pub static FINDER: Finder = Finder {
    ask: &LIST_ASK,
    read: listed,
    join: |f, _| format!("/t {}, {JOIN_WORD}", f.leader),
    join_does:
        "Sends the leader the tell that asks to join. It works while the fellowship is open.",
    by_player: false,
};

/// What a player tells a leader to join.
const JOIN_WORD: &str = "xp";

/// The switch's name and what it does.
const SWITCH: &str = "Join Area Fellowships";
const SWITCH_DOES: &str = "In some areas the server runs one fellowship for everyone there. With this on you join it when you arrive and leave your own.";

/// What an area's own fellowship says of itself.
const RUN_BY: &str = "The server runs this fellowship. You leave it when you leave the area.";

/// How long the server makes the player wait to turn the switch on after they turned it.
const SWITCH_RESTS: f64 = 10.0;

const HEADER: &str = "[FSHIP]: Fellowships in your area:";
const NONE: &str = "No fellowships found in your area.";
const RULE: &str = "---------------------------";
/// How the server names the leader of an area's own fellowship.
const SERVER: &str = "the server";

// A fellowship's name can hold anything, so the last leader on the line is the server's.
static ROW: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*'(.+)' led by (.+?)( \(FULL\))?( \(Leader not in area\))?$"));
static WAIT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\[FSHIP\]: Please wait (\d+) seconds before using this command again\.$")
});
static AREA: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Auto fellowship is (ON|OFF)(?:: .+| - you are in the (.+) fellowship \([\d,]+ members\)\. Use .+|\. Use .+)$",
    )
});
static AREA_WAIT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Wait (\d+) s before switching auto fellowship again\.$"));

static JOINED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^You joined the (.+) fellowship with everyone here\. .+$"));
static LEFT: LazyLock<Regex> = LazyLock::new(|| re(r"^You left the (.+) fellowship\.$"));
static RENAMED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Your area fellowship is now called (.+)\.$"));

/// One fellowship's line; an area's own has no leader.
fn row(line: &str) -> Option<Listed> {
    let c = ROW.captures(line.trim_end())?;
    let leader = if &c[2] == SERVER { "" } else { &c[2] };
    let away = c.get(4).map_or("", |_| "Leader is elsewhere");
    Some(Listed {
        name: c[1].to_owned(),
        leader: leader.to_owned(),
        note: away.to_owned(),
        full: c.get(3).is_some(),
        ..Listed::default()
    })
}

/// The fellowships of an answer that a player can ask to join, so none of an area's own: the
/// server takes them into those itself.
fn listed(lines: &[String]) -> Option<Vec<Listed>> {
    let first = lines.first()?.trim_end();
    if !matches!(first, HEADER | NONE) {
        return None;
    }
    let rows = lines.iter().filter_map(|l| row(l));
    Some(rows.filter(|f| !f.leader.is_empty()).collect())
}

/// The command that turns joining an area's own fellowship on or off.
const fn area_command(on: bool) -> &'static str {
    if on {
        "/autofellow on"
    } else {
        "/autofellow off"
    }
}

/// An area's own fellowships, as last heard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fellowships {
    /// Whether the character joins them by itself.
    pub joins: Option<bool>,
    /// The one the character is in.
    pub area: Option<String>,
    /// When the server takes the switch turned on again.
    ready_at: f64,
    /// The switch's place this frame, for tests.
    pub switch: Option<Rect>,
}

impl Fellowships {
    /// Reads a line; whether it was about an area's fellowship.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        if let Some(c) = AREA.captures(line) {
            self.joins = Some(&c[1] == "ON");
            self.area = c.get(2).map(|name| name.as_str().to_owned());
        } else if let Some(c) = AREA_WAIT.captures(line) {
            self.ready_at = c[1].parse().map_or(now, |s: f64| now + s);
        } else if let Some(c) = JOINED.captures(line).or_else(|| RENAMED.captures(line)) {
            self.area = Some(c[1].to_owned());
        } else if LEFT
            .captures(line)
            .is_some_and(|c| self.area.as_deref() == Some(&c[1]))
        {
            self.area = None;
        } else {
            return false;
        }
        true
    }

    /// Whether the fellowship called `name` is the area's own the character is in.
    #[must_use]
    pub fn runs(&self, name: &str) -> bool {
        self.area.as_deref() == Some(name)
    }

    /// The switch's height in layout units, with a line over it in an area's own fellowship.
    #[must_use]
    pub fn row_h(&self, name: Option<&str>) -> f32 {
        if name.is_some_and(|n| self.runs(n)) {
            48.0
        } else {
            28.0
        }
    }

    /// The switch in `r`, read once when it first shows.
    pub fn draw_switch(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let now = v.now();
        let want = Want::new(&AREA_ASK);
        if self.joins.is_none() && v.asks.state(want.key()) == Reading::None {
            v.want(want);
        }
        let dim = v.st.dim;
        let h = 24.0 * v.k();
        if r.h > h * 1.5 {
            let line = Rect::new(r.x + 8.0 * v.k(), r.y, r.w - 16.0 * v.k(), r.h - h);
            v.cut(&dim, line, Align::Left, RUN_BY);
        }
        let r = Rect::new(r.x, r.bottom() - h, r.w / 2.0 - 8.0 * v.k(), h);
        self.switch = Some(r);
        let on = self.joins.unwrap_or(false);
        let rests = if on { 0.0 } else { self.ready_at - now };
        if self.joins.is_none() || rests > 0.0 {
            kit::check_row_greyed(v.p, r, on, &dim, SWITCH);
        } else if let Some(on) = kit::check_row(v.p, v.ctx, r, on, &dim, SWITCH) {
            self.ready_at = now + SWITCH_RESTS;
            v.say(area_command(on).to_owned());
        }
        if v.ctx.over_quiet(&r) {
            let mut does = vec![SWITCH_DOES.to_owned()];
            if rests > 0.0 {
                does.push(format!(
                    "The server lets you turn this on again in {:.0} seconds.",
                    rests.ceil()
                ));
            }
            *v.tip = Some((SWITCH.to_owned(), does));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes `lines` as the answer to `/fship list`; whether the last ended it, and what it read.
    fn answer(lines: &[&str]) -> (bool, Option<Vec<Listed>>) {
        let (mut so_far, mut ended) = (Vec::new(), false);
        for l in lines {
            ended = (LIST_ASK.answers)(l, 0, &so_far).unwrap_or_else(|| panic!("{l}"));
            so_far.push((*l).to_owned());
        }
        (ended, listed(&so_far))
    }

    #[test]
    fn the_fellowships_nearby_are_read_and_an_area_s_own_left_out() {
        let (ended, rows) = answer(&[
            HEADER,
            "  'Tusker's Bane' led by Borin the Bold",
            "  'Led by 'Nobody' led by Asha (FULL)",
            "  'Far Hunters' led by Wren (FULL) (Leader not in area)",
            "  'Valley of Death' led by the server",
            RULE,
        ]);
        let rows = rows.unwrap();
        assert!(ended);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].name, "Tusker's Bane");
        assert_eq!((FINDER.join)(&rows[0], ""), "/t Borin the Bold, xp");
        assert_eq!(rows[1].leader, "Asha");
        assert!(rows[2].full && rows[2].note == "Leader is elsewhere");
        assert_eq!(answer(&[NONE]).1, Some(vec![]));
    }

    #[test]
    fn a_list_asked_for_too_soon_is_a_refusal() {
        let wait = "[FSHIP]: Please wait 7 seconds before using this command again.";
        assert_eq!(answer(&[wait]), (true, None));
        assert_eq!((LIST_ASK.answers)("  'Hunters' led by Borin", 0, &[]), None);
    }

    #[test]
    fn the_area_fellowship_switch_is_read() {
        let mut f = Fellowships::default();
        let on = "Auto fellowship is ON - you are in the Valley of Death fellowship (14 members). Use /autofellow on or /autofellow off.";
        assert_eq!((AREA_ASK.answers)(on, 0, &[]), Some(true));
        assert!(f.hear(on, 1.0));
        assert_eq!(f.joins, Some(true));
        assert_eq!(f.area.as_deref(), Some("Valley of Death"));
        f.hear(
            "Auto fellowship is OFF: you stay out of area fellowships and keep your own.",
            2.0,
        );
        assert_eq!((f.joins, f.area.clone()), (Some(false), None));
        f.hear("Wait 4 s before switching auto fellowship again.", 3.0);
        assert!((f.ready_at - 7.0).abs() < f64::EPSILON);
        f.hear(
            "Auto fellowship is ON. Use /autofellow on or /autofellow off.",
            3.0,
        );
        assert_eq!(f.joins, Some(true));
    }

    #[test]
    fn an_area_s_fellowship_is_followed_as_the_character_comes_and_goes() {
        let mut f = Fellowships::default();
        f.hear("You joined the Tier 12 Hunters fellowship with everyone here. Type /autofellow off to leave it.", 1.0);
        assert_eq!(f.area.as_deref(), Some("Tier 12 Hunters"));
        f.hear("Your area fellowship is now called Night Shift.", 2.0);
        assert_eq!(f.area.as_deref(), Some("Night Shift"));
        assert!(!f.hear("You left the Lantern Company fellowship.", 3.0));
        assert!(f.hear("You left the Night Shift fellowship.", 3.0));
        assert_eq!(f.area, None);
    }
}
