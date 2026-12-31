//! The bounties a character has going, pushed as one text quality: a version and the slots there
//! are, then a part for each slot, with `;` between parts and `|` between a part's fields.

use std::sync::LazyLock;

use regex::Regex;

use super::{commas, re};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::servers::shell::{bar_room, View, GOLD, GREEN};

/// The text quality that holds them.
pub const QUALITY: u32 = 57702;

/// The form of it this reads.
const VERSION: &str = "v3";

const FIELDS: usize = 16;

/// What counts for a bounty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Any kill in its place.
    Sweep,
    /// Kills of one species.
    Species,
}

/// A bounty in one of the slots.
#[derive(Debug, Clone, PartialEq)]
pub struct Bounty {
    pub name: String,
    pub kind: Kind,
    /// The kills counted, which can be a part of one.
    pub progress: f64,
    pub kills: u32,
    /// The species, for a bounty on one.
    pub target: String,
    pub reward: Reward,
    /// Where it counts, short ("T15") and in full.
    pub place_short: String,
    pub place: String,
}

/// What a bounty gives. A mystery one has no item and no pictures until it is done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reward {
    pub wcid: u32,
    pub amount: u32,
    pub name: String,
    /// What the item does, in its own words.
    pub text: String,
    /// The pictures of its icon, zero for none.
    pub icon: u32,
    pub overlay: u32,
    pub underlay: u32,
}

/// A slot of the ledger, by the number the server knows it by.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub key: u32,
    pub bounty: Option<Bounty>,
}

impl Bounty {
    /// How far along it is, 0 to 1.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn part(&self) -> f32 {
        if self.kills == 0 {
            return 0.0;
        }
        (self.progress / f64::from(self.kills)).clamp(0.0, 1.0) as f32
    }

    /// What it wants killed, and where.
    fn asks(&self) -> String {
        match self.kind {
            Kind::Sweep => format!("Any creature  ·  {}", self.place),
            Kind::Species => format!("{}  ·  {}", self.target, self.place),
        }
    }

    /// Its kills: "412 of 500", with a part of a kill where there is one.
    #[must_use]
    pub fn kills_said(&self) -> String {
        #[allow(clippy::cast_possible_truncation)]
        let whole = self.progress.floor() as i64;
        let part = self.progress - self.progress.floor();
        let part = if part < 0.05 || part >= 0.95 {
            String::new()
        } else {
            format!("{part:.1}")[1..].to_owned()
        };
        format!("{}{part} of {}", commas(whole), commas(self.kills.into()))
    }
}

impl Reward {
    /// The reward and how many: "5 Enlightened Coins".
    fn said(&self) -> String {
        if self.amount > 1 {
            format!("{} {}", commas(self.amount.into()), self.name)
        } else {
            self.name.clone()
        }
    }
}

fn bounty(f: &[&str]) -> Option<Bounty> {
    Some(Bounty {
        kind: match f[2] {
            "1" => Kind::Sweep,
            "2" => Kind::Species,
            _ => return None,
        },
        progress: f[3].parse().ok().filter(|p: &f64| p.is_finite())?,
        kills: f[4].parse().ok()?,
        target: f[5].to_owned(),
        reward: Reward {
            wcid: f[6].parse().ok()?,
            amount: f[7].parse().ok()?,
            icon: f[8].parse().ok()?,
            overlay: f[9].parse().ok()?,
            underlay: f[10].parse().ok()?,
            name: f[12].to_owned(),
            text: f[13].to_owned(),
        },
        name: f[11].to_owned(),
        place_short: f[14].to_owned(),
        place: f[15].to_owned(),
    })
}

/// The slots `text` holds, in the server's order. `None` for a form this doesn't know; a slot
/// that can't be read is left out.
#[must_use]
pub fn read(text: &str) -> Option<Vec<Slot>> {
    let mut parts = text.split(';');
    let (version, _) = parts.next()?.split_once('|')?;
    if version != VERSION {
        return None;
    }
    Some(
        parts
            .filter_map(|p| {
                let f: Vec<&str> = p.split('|').collect();
                let key = f[0].parse().ok()?;
                let bounty = match f.len() {
                    2 if f[1] == "empty" => None,
                    n if n >= FIELDS => Some(bounty(&f)?),
                    _ => return None,
                };
                Some(Slot { key, bounty })
            })
            .collect(),
    )
}

/// Gives up the bounty in slot `key`. The server says what it forfeits, and does it when the same
/// command comes again.
fn abandon_command(key: u32) -> String {
    format!("/bounty abandon {key}")
}

/// What the server says a bounty given up forfeits, and how long it waits for the command again.
static ASKS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(Abandoning your bounty #(\d+) forfeits it .+) To abandon it, type .+ again within (\d+) seconds\. .+$",
    )
});
static GONE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Bounty #(\d+) (?:abandoned: .+|is empty\. Nothing to abandon\.)$"));

/// How long a bounty's button waits for the server to say what it forfeits: past the longest the
/// server can keep a question open unheard, since the command sent again would then be a yes.
const UNHEARD: f64 = 600.0;

/// What the server would forfeit on the same command again.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    key: u32,
    until: f64,
    says: String,
}

/// The ledger as pushed, and the bounty the player is giving up.
#[derive(Debug, Default)]
pub struct Bounties {
    text: Option<String>,
    /// The slots, in the server's order; `None` before it has sent any.
    pub slots: Option<Vec<Slot>>,
    /// The slot a first command went for, until the server answers, and when.
    sent: Option<(u32, f64)>,
    asked: Option<Asked>,
    /// The slot whose row asks the player.
    confirm: Option<u32>,
    scroll: f32,
    /// The buttons drawn this frame, by their words and slot, for tests.
    pub controls: Vec<(&'static str, u32, Rect)>,
}

const ROW: f32 = 40.0;
const HEAD: f32 = 21.0;

impl Bounties {
    /// Follows the pushed text, and lets a question the server no longer keeps go.
    pub fn follow(&mut self, text: Option<&str>, now: f64) {
        if self.text.as_deref() != text {
            self.text = text.map(str::to_owned);
            self.slots = text.and_then(read);
        }
        if self.asked.as_ref().is_some_and(|a| now >= a.until) {
            self.asked = None;
            self.confirm = None;
        }
        if self.sent.is_some_and(|(_, at)| now - at > UNHEARD) {
            self.sent = None;
        }
    }

    /// Reads a line; whether it was about giving a bounty up.
    pub fn hear(&mut self, line: &str, now: f64) -> bool {
        if let Some(c) = ASKS.captures(line) {
            let (Ok(key), Ok(seconds)) = (c[2].parse(), c[3].parse::<f64>()) else {
                return false;
            };
            // Asked for in the chat, the row does not ask as well.
            if self.sent.take().is_some_and(|(k, _)| k == key) {
                self.confirm = Some(key);
            }
            self.asked = Some(Asked {
                key,
                until: now + seconds,
                says: c[1].to_owned(),
            });
        } else if GONE.is_match(line) {
            self.sent = None;
            self.asked = None;
            self.confirm = None;
        } else {
            return false;
        }
        true
    }

    /// Abandon pressed on slot `key` at `now`: the command to send. None goes while the server
    /// still waits for the same one again, since that would forfeit the bounty at once.
    fn abandon(&mut self, key: u32, now: f64) -> Option<String> {
        if self
            .asked
            .as_ref()
            .is_some_and(|a| a.key == key && now < a.until)
        {
            self.confirm = Some(key);
            return None;
        }
        self.sent = Some((key, now));
        Some(abandon_command(key))
    }

    /// The player's yes to giving up slot `key`: the command to send.
    fn forfeit(&mut self, key: u32) -> Option<String> {
        self.confirm = None;
        self.asked.take().filter(|a| a.key == key)?;
        Some(abandon_command(key))
    }

    /// The bounties going, and the slots there are.
    #[must_use]
    pub fn in_use(&self) -> (usize, usize) {
        let slots = self.slots.as_deref().unwrap_or_default();
        let going = slots.iter().filter(|s| s.bounty.is_some()).count();
        (going, slots.len())
    }

    /// Draws the page in `r`.
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        self.controls.clear();
        let (going, all) = self.in_use();
        if all > 0 {
            let line = Rect::new(r.x, r.y, r.w, 18.0 * k);
            let says = format!("{going} of {all} slots in use");
            v.p.text_in(&st.dim, line, Align::Right, &says);
        }
        let r = v.title("icon.target", "Your Bounties", r);
        let slots = self.slots.clone().unwrap_or_default();
        if going == 0 {
            let well = Rect::new(r.x, r.y, r.w, 74.0 * k);
            kit::well(v.p, well);
            let says = if self.slots.is_some() {
                "You have no bounties going. To start one, use a bounty from your pack on your Bounty Ledger."
            } else {
                "The server has not sent your bounties yet."
            };
            v.cut(&st.dim, well, Align::Centre, says);
            return;
        }
        let foot = 26.0 * k;
        let asks = self
            .asked
            .as_ref()
            .filter(|a| self.confirm == Some(a.key))
            .map(|a| a.says.clone());
        let asks = asks.map(|says| v.p.wrap(&st.text, &says, r.w - 24.0 * k));
        #[allow(clippy::cast_precision_loss)]
        let asks_h = asks
            .as_ref()
            .map_or(0.0, |l| 17.0 * k * l.len() as f32 + 16.0 * k);
        #[allow(clippy::cast_precision_loss)]
        let content = ROW * k * slots.len() as f32;
        let room = r.h - foot - asks_h - HEAD * k - 10.0 * k;
        let well = Rect::new(r.x, r.y, r.w, HEAD * k + content.min(room) + 10.0 * k);
        kit::well(v.p, well);
        self.table(v, &slots, well, content);
        let mut y = well.bottom() + 8.0 * k;
        if let Some(lines) = asks {
            let at = Rect::new(r.x, y, r.w, asks_h - 8.0 * k);
            v.p.fill(at, 0x18FF_FFFF);
            v.p.fill(Rect::new(at.x, at.y, 2.0 * k, at.h), GOLD);
            let mut line = at.y + 4.0 * k;
            for l in &lines {
                v.p.text(&st.text, at.x + 12.0 * k, line, l);
                line += 17.0 * k;
            }
            y += asks_h;
        }
        let says = "To start a bounty, use one from your pack on your Bounty Ledger. Kills update here on their own.";
        v.para(r.x, y, r.w, says);
    }

    fn table(&mut self, v: &mut View<'_, '_, '_>, slots: &[Slot], well: Rect, content: f32) {
        let k = v.k();
        let st = v.st;
        let head = Rect::new(
            well.x + 10.0 * k,
            well.y + 5.0 * k,
            well.w - 20.0 * k,
            HEAD * k,
        );
        let area = Rect::new(
            well.x + 4.0 * k,
            head.bottom(),
            well.w - 8.0 * k,
            well.bottom() - 5.0 * k - head.bottom(),
        );
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.scroll);
        let bar = bar_room(v.p, area, content);
        let w = area.w - bar - 12.0 * k;
        let x = head.x;
        // Each column's start and width, across what the buttons leave.
        let buttons = 190.0 * k;
        let rest = w - buttons - 28.0 * k;
        let name = (x + 28.0 * k, rest * 0.38);
        let kills = (name.0 + name.1 + 10.0 * k, rest * 0.24);
        let reward = (kills.0 + kills.1 + 14.0 * k, rest * 0.38 - 24.0 * k);
        let cell = |(x, w): (f32, f32), y: f32, h: f32| Rect::new(x, y, w, h);
        v.p.text_in(&st.small, head, Align::Left, "#");
        v.p.text_in(&st.small, cell(name, head.y, head.h), Align::Left, "Bounty");
        v.p.text_in(
            &st.small,
            cell(kills, head.y, head.h),
            Align::Right,
            "Kills",
        );
        v.p.text_in(
            &st.small,
            cell(reward, head.y, head.h),
            Align::Left,
            "Reward",
        );
        v.p.list.push_clip(area);
        let mut y = area.y - offset;
        for (i, slot) in slots.iter().enumerate() {
            let row = Rect::new(area.x, y, area.w - bar, ROW * k);
            y += row.h;
            if row.bottom() <= area.y || row.y >= area.bottom() {
                continue;
            }
            if i % 2 == 0 {
                v.p.fill(row, 0x10FF_FFFF);
            }
            let number = Rect::new(x, row.y, 24.0 * k, row.h);
            v.p.text_in(&st.dim, number, Align::Left, &slot.key.to_string());
            let Some(b) = &slot.bounty else {
                v.p.text_in(&st.dim, cell(name, row.y, row.h), Align::Left, "Empty slot");
                continue;
            };
            let (over, under) = (row.y + 3.0 * k, row.y + 20.0 * k);
            let h = 17.0 * k;
            v.cut(&st.text, cell(name, over, h), Align::Left, &b.name);
            v.cut(&st.small, cell(name, under, h), Align::Left, &b.asks());
            v.cut(
                &st.text,
                cell(kills, over, h),
                Align::Right,
                &b.kills_said(),
            );
            let gauge = Rect::new(kills.0, under + 4.0 * k, kills.1, 9.0 * k);
            let colour = if b.part() >= 1.0 { GREEN } else { GOLD };
            kit::gauge(v.p, gauge, b.part(), colour);
            v.cut(
                &st.text,
                cell(reward, over, h),
                Align::Left,
                &b.reward.said(),
            );
            v.cut(
                &st.small,
                cell(reward, under, h),
                Align::Left,
                &b.reward.text,
            );
            let at = Rect::new(x + w - buttons, row.y + 8.0 * k, buttons, 24.0 * k);
            self.buttons(v, slot.key, at);
        }
        v.p.list.pop_clip();
    }

    /// The row's button, or the two that answer the server's question, at the right of `r`.
    fn buttons(&mut self, v: &mut View<'_, '_, '_>, key: u32, r: Rect) {
        let k = v.k();
        let now = v.now();
        let one = Rect::new(r.right() - 92.0 * k, r.y, 92.0 * k, r.h);
        if self.confirm == Some(key) && self.asked.as_ref().is_some_and(|a| a.key == key) {
            let two = Rect::new(r.x, r.y, 92.0 * k, r.h);
            self.controls
                .extend([("Forfeit It", key, two), ("Keep", key, one)]);
            if kit::button_danger(v.p, v.ctx, two, "Forfeit It", true) {
                if let Some(text) = self.forfeit(key) {
                    v.say(text);
                }
            } else if kit::button(v.p, v.ctx, one, "Keep", true) {
                self.confirm = None;
            }
            return;
        }
        // One at a time: the server keeps one question open.
        let free = self.sent.is_none();
        self.controls.push(("Abandon", key, one));
        if kit::button(v.p, v.ctx, one, "Abandon", free) {
            if let Some(text) = self.abandon(key, now) {
                v.say(text);
            }
        }
        if v.ctx.over_quiet(&one) {
            let does = "Gives this bounty up. The server first says what you forfeit.";
            *v.tip = Some(("Abandon".to_owned(), vec![does.to_owned()]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUSHED: &str = "v3|1,2,3,4;\
        1|15|1|812.5|2000||300123|3|100667|0|100668|Sweep of the Fifteenth|Bag of Rebirth|Use this, then wait.|T15|T15 lands or higher;\
        2|0|2|40|100|Tusker|0|1|0|0|0|Tusker Hunt|Mystery reward|A mystery: revealed when the bounty is done.|VoD|Valley of Death;\
        3|empty;4|empty";

    #[test]
    fn the_slots_are_read_in_order() {
        let slots = read(PUSHED).unwrap();
        assert_eq!(
            slots.iter().map(|s| s.key).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        let b = slots[0].bounty.as_ref().unwrap();
        assert_eq!(b.name, "Sweep of the Fifteenth");
        assert_eq!(b.kind, Kind::Sweep);
        assert!((b.progress - 812.5).abs() < f64::EPSILON);
        assert!((b.part() - 0.40625).abs() < 1e-6);
        assert_eq!((b.reward.wcid, b.reward.amount), (300_123, 3));
        assert_eq!(b.reward.name, "Bag of Rebirth");
        assert_eq!((b.reward.icon, b.reward.underlay), (100_667, 100_668));
        assert_eq!(b.place_short, "T15");
        assert_eq!(b.kills_said(), "812.5 of 2,000");
        assert_eq!(b.reward.said(), "3 Bag of Rebirth");
        assert_eq!(b.asks(), "Any creature  ·  T15 lands or higher");
        assert!(slots[3].bounty.is_none());
    }

    #[test]
    fn a_mystery_reward_has_no_item() {
        let slots = read(PUSHED).unwrap();
        let b = slots[1].bounty.as_ref().unwrap();
        assert_eq!(b.reward.icon, 0);
        assert_eq!(b.reward.said(), "Mystery reward");
        assert_eq!(b.kills_said(), "40 of 100");
        assert_eq!(b.kind, Kind::Species);
        assert_eq!(b.target, "Tusker");
        assert_eq!(b.place, "Valley of Death");
    }

    #[test]
    fn a_form_it_does_not_know_is_not_guessed_at() {
        assert_eq!(read(""), None);
        assert_eq!(read("v4|1;1|empty"), None);
        assert_eq!(read("v3|"), Some(vec![]));
        let odd = "v3|1,2;1|15|7|1|2|||||||||||;2|empty";
        assert_eq!(read(odd).unwrap().len(), 1);
    }

    const ASKED: &str = "Abandoning your bounty #2 forfeits it and its reward: Tusker Hunt -> Mystery reward (40/100 in VoD). To abandon it, type /bounty abandon 2 again within 30 seconds. To keep it, do nothing.";

    #[test]
    fn a_bounty_is_forfeited_only_on_the_player_s_second_yes() {
        let mut b = Bounties::default();
        b.follow(Some(PUSHED), 0.0);
        assert_eq!(b.in_use(), (2, 4));
        assert_eq!(b.abandon(2, 1.0).as_deref(), Some("/bounty abandon 2"));
        assert_eq!(b.confirm, None, "the server is heard first");
        assert!(b.hear(ASKED, 2.0));
        assert_eq!(b.confirm, Some(2));
        assert!(b.asked.as_ref().unwrap().says.ends_with("in VoD)."));
        assert_eq!(b.forfeit(2).as_deref(), Some("/bounty abandon 2"));
        assert_eq!(b.forfeit(2), None);
        assert!(b.hear("Bounty #2 abandoned: Tusker Hunt", 3.0));
    }

    #[test]
    fn abandon_pressed_again_after_keep_asks_again_and_sends_nothing() {
        let mut b = Bounties::default();
        b.follow(Some(PUSHED), 0.0);
        b.abandon(2, 1.0);
        b.hear(ASKED, 2.0);
        b.confirm = None;
        assert_eq!(
            b.abandon(2, 10.0),
            None,
            "the server would take it as a yes"
        );
        assert_eq!(b.confirm, Some(2));
        b.follow(Some(PUSHED), 33.0);
        assert_eq!((b.confirm, b.asked.clone()), (None, None));
        assert!(b.abandon(2, 34.0).is_some());
        // Typed in the chat, the server's question is known and the row does not ask.
        let mut b = Bounties::default();
        assert!(b.hear(ASKED, 1.0) && b.confirm.is_none());
        assert_eq!(b.abandon(2, 2.0), None);
    }
}
