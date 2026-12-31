//! The Bosses page: a card for each boss in season, the rewards that wait, the bosses out of
//! season, and the live events and festivals.

use super::super::asks::Want;
use super::super::shell::{inside, Card, Press, View, GOLD, GREEN};
use super::super::Page;
use super::bosses::{day_and_time, Boss, Bosses, Events, State};
use super::table::{self, Column, Row, Tone};
use super::{sentence, Clock, Hollowtide, BOSSES, BOSSES_PAGE, EVENTS, FESTIVAL, WAYPOINT};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;

/// A boss's card, in layout units.
const CARD_H: f32 = 124.0;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `2d 4h`, `2h 48m` or `18m`, and `less than a minute`.
pub(super) fn span(seconds: i64) -> String {
    let m = seconds.max(0) / 60;
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, 0) => "less than a minute".to_owned(),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// `18 minutes`, `1 minute`.
fn minutes(n: i64) -> String {
    let end = if n == 1 { "" } else { "s" };
    format!("{n} minute{end}")
}

/// How a boss stands at a moment: what his mark says and its colour, and the first row of his
/// card.
struct Stands {
    mark: String,
    colour: Option<u32>,
    row: (&'static str, String),
}

/// `boss` as read at `read_at`, on `clock`.
fn stands(boss: &Boss, read_at: f64, clock: &Clock) -> Stands {
    let (now, read) = (clock.unix(clock.now), clock.unix(read_at));
    match boss.state {
        State::Abroad { minutes: left } => {
            let left = i64::from(left) * 60 - (now - read);
            if left <= 0 {
                return Stands {
                    mark: "Withdrawn".into(),
                    colour: None,
                    row: ("Withdrew", "Refresh to read what comes next".into()),
                };
            }
            Stands {
                mark: "Abroad now".into(),
                colour: Some(GREEN),
                row: ("Withdraws in", minutes((left + 59) / 60)),
            }
        }
        State::Defeated { returns } => Stands {
            mark: "Defeated".into(),
            colour: None,
            row: ("Returns", returns.local(clock.offset)),
        },
        State::Rises { stays, .. } => {
            let at = boss.rises_at(read).unwrap_or(now);
            let stays = minutes(i64::from(stays));
            let when = day_and_time(at, now, clock.offset);
            if at <= now {
                return Stands {
                    mark: "Rising now".into(),
                    colour: Some(GREEN),
                    row: ("Rose", format!("{when}, stays {stays}")),
                };
            }
            Stands {
                mark: format!("Rises in {}", span(at - now)),
                colour: Some(GOLD),
                row: ("Rises", format!("{when}, stays {stays}")),
            }
        }
    }
}

/// The Overview's World Boss card: a boss abroad, else the next to rise.
pub(super) fn boss_card(read: Option<(&Bosses, f64)>, clock: &Clock) -> Card {
    let card = Card {
        title: "World Boss",
        mark: "icon.swords",
        buttons: vec![("All Bosses", Press::Go(Page::Own(BOSSES_PAGE)))],
        ..Card::default()
    };
    let Some((bosses, at)) = read else {
        return Card {
            note: Some("Not read yet".into()),
            ..card
        };
    };
    if bosses.off {
        return Card {
            big: Some("None scheduled".into()),
            note: Some("The server has its boss schedule switched off.".into()),
            ..card
        };
    }
    let read_at = clock.unix(at);
    // A boss abroad comes first, then the soonest rising, then a defeated one.
    let soonest = bosses.bosses.iter().min_by_key(|b| match b.state {
        State::Abroad { .. } => (0, 0),
        State::Rises { .. } => (1, b.rises_at(read_at).unwrap_or(0)),
        State::Defeated { .. } => (2, 0),
    });
    let Some(boss) = soonest else {
        return Card {
            big: Some("None in season".into()),
            ..card
        };
    };
    let s = stands(boss, at, clock);
    let mut rows = vec![(s.row.0.to_owned(), s.row.1)];
    if !boss.region.is_empty() {
        rows.push((format!("Somewhere in {}", boss.region), String::new()));
    }
    Card {
        big: Some(boss.name.clone()),
        rows,
        note: Some(s.mark),
        ..card
    }
}

/// The Overview's Live Event card.
pub(super) fn event_card(read: Option<(&Events, f64)>, now: f64) -> Card {
    let card = Card {
        title: "Live Event",
        mark: "icon.flag",
        ..Card::default()
    };
    let Some((events, at)) = read else {
        return Card {
            note: Some("Not read yet".into()),
            ..card
        };
    };
    let next = events.next.as_ref().map(|(title, when)| {
        let what = if title.is_empty() { "The next" } else { title };
        format!("{what} comes {}", when_since(when, now - at))
    });
    let Some(e) = &events.now else {
        return Card {
            big: Some("None now".into()),
            note: next.or_else(|| Some(events.note.clone()).filter(|n| !n.is_empty())),
            ..card
        };
    };
    let mut rows = Vec::new();
    if let Some(left) = remains(e.minutes, now - at) {
        rows.push((left, String::new()));
    }
    rows.push((sentence(&e.levels), e.place.clone()));
    Card {
        big: Some(e.title.clone()),
        rows,
        note: next,
        buttons: vec![("Set Waypoint", Press::Own(WAYPOINT))],
        ..card
    }
}

/// `About 24 minutes remain`, `since` seconds after the server said `minutes`.
fn remains(minutes: Option<u32>, since: f64) -> Option<String> {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: seconds since a reading.
    let left = i64::from(minutes?) - since as i64 / 60;
    Some(match left {
        i64::MIN..=0 => "Its time is up".to_owned(),
        1 => "Ends within the minute".to_owned(),
        n => format!("About {n} minutes remain"),
    })
}

/// The server's `in about 40 minutes`, `since` seconds after it said so.
fn when_since(when: &str, since: f64) -> String {
    let said = when
        .strip_prefix("in about ")
        .and_then(|w| w.strip_suffix(" minutes"))
        .and_then(|n| n.parse::<i64>().ok());
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: seconds since a reading.
    match said.map(|n| n - since as i64 / 60) {
        Some(n) if n > 1 => format!("in about {n} minutes"),
        Some(_) => "any moment now".to_owned(),
        None => when.to_owned(),
    }
}

fn through((month, day): (u8, u8)) -> String {
    let name = MONTHS.get(usize::from(month).wrapping_sub(1));
    name.map_or_else(String::new, |m| format!("Through {m} {day}"))
}

impl Hollowtide {
    pub(super) fn bosses_page(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let mut r = v.title("icon.swords", "World Bosses", r);
        let down = |r: Rect, y: f32| Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0));
        let lone = |r: Rect| Rect::new(r.x, r.y, r.w, 60.0 * k);
        if let Some((read, at)) = self.bosses.clone() {
            if read.off {
                table::empty(v, lone(r), "World bosses are not on a schedule right now.");
                r = down(r, r.y + 72.0 * k);
            } else {
                r = down(r, self.boss_cards(v, &read, at, r));
                if read.rewards > 0 {
                    r = down(r, self.rewards_bar(v, read.rewards, r));
                }
                r = down(r, self.away_table(v, &read, r));
            }
        } else {
            let well = lone(r);
            kit::well(v.p, well);
            v.unread((&BOSSES, 0), well);
            r = down(r, r.y + 72.0 * k);
        }
        self.events_table(v, r);
    }

    /// The bosses in season, two to a row; where they end.
    fn boss_cards(&self, v: &mut View<'_, '_, '_>, read: &Bosses, at: f64, r: Rect) -> f32 {
        let k = v.k();
        let gap = 10.0 * k;
        let w = (r.w - gap) / 2.0;
        let clock = self.clock.at(v.now());
        if read.bosses.is_empty() {
            let well = Rect::new(r.x, r.y, r.w, 60.0 * k);
            table::empty(v, well, "No boss is in season.");
            return well.bottom() + 12.0 * k;
        }
        let mut bottom = r.y;
        for (i, boss) in read.bosses.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a handful of bosses.
            let card = Rect::new(
                r.x + (w + gap) * (i % 2) as f32,
                r.y + (CARD_H * k + gap) * (i / 2) as f32,
                w,
                CARD_H * k,
            );
            bottom = card.bottom() + 12.0 * k;
            kit::card(v.p, card);
            let c = inside(card, k);
            let s = stands(boss, at, &clock);
            let style = v.st.text;
            let style = s.colour.map_or(v.st.dim, |c| style.colour(c));
            let mark_w = v.p.measure(&style, &s.mark).min(c.w * 0.5);
            let top = Rect::new(c.x, c.y, c.w, 24.0 * k);
            v.p.text_in(&style, top, Align::Right, &s.mark);
            let name = Rect::new(c.x, c.y, c.w - mark_w - 10.0 * k, 24.0 * k);
            v.cut(&v.st.big.clone(), name, Align::Left, &boss.name);
            // The first after a defeat is his return, told above.
            let (then, skip) = match boss.state {
                State::Rises { .. } => ("After that", 0),
                State::Defeated { .. } => ("After that", 1),
                State::Abroad { .. } => ("Next risings", 0),
            };
            let later = boss.later.iter().skip(skip);
            let later: Vec<String> = later.map(|t| t.local(clock.offset)).collect();
            let victory = boss.bonus_had.map(|had| {
                if had {
                    ("Bonus reward received this week", v.st.dim)
                } else {
                    ("Bonus reward still open this week", v.st.text.colour(GREEN))
                }
            });
            let text = v.st.text;
            let mut rows = vec![(s.row.0, s.row.1, text)];
            if !boss.region.is_empty() {
                rows.push(("Region", sentence(&boss.region), text));
            }
            if !later.is_empty() {
                rows.push((then, later.join(", "), text));
            }
            if let Some((says, style)) = victory {
                rows.push(("First victory", says.to_owned(), style));
            }
            let mut y = c.y + 28.0 * k;
            for (what, says, style) in rows {
                let line = 17.0 * k;
                let label = Rect::new(c.x, y, 94.0 * k, line);
                v.cut(&v.st.dim.clone(), label, Align::Left, what);
                let at = Rect::new(c.x + 100.0 * k, y, c.w - 100.0 * k, line);
                v.cut(&style, at, Align::Left, &says);
                y += line;
            }
        }
        bottom
    }

    fn rewards_bar(&mut self, v: &mut View<'_, '_, '_>, rewards: u32, r: Rect) -> f32 {
        let k = v.k();
        let at = Rect::new(r.x, r.y, r.w, 32.0 * k);
        let text = if rewards == 1 {
            "1 reward waits for room in your pack.".to_owned()
        } else {
            format!("{rewards} rewards wait for room in your pack.")
        };
        table::bar(v, at, GOLD, &text);
        let place = (at.right() - 6.0 * k, at.y + 4.0 * k);
        if table::button(v, place, true, "Claim", true, &mut self.controls).0 {
            v.say("/worldboss claim".to_owned());
            let now = v.now();
            v.asks.after_change(Want::new(&BOSSES), now);
        }
        at.bottom() + 12.0 * k
    }

    fn away_table(&mut self, v: &mut View<'_, '_, '_>, read: &Bosses, r: Rect) -> f32 {
        let k = v.k();
        if read.away.is_empty() {
            return r.y;
        }
        v.titled(r.x, r.y, "icon.hourglass", "Out of Season");
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, table::height(read.away.len()) * k);
        let rows: Vec<Row> = read
            .away
            .iter()
            .map(|(name, festival)| Row::of([name.clone(), sentence(festival)]))
            .collect();
        let columns = [
            Column("Boss", 260.0, Align::Left),
            Column("Rises During", 0.0, Align::Left),
        ];
        let (bottom, _) = table::draw(v, &columns, &rows, &mut 0.0, &mut self.controls, list);
        bottom + 12.0 * k
    }

    fn events_table(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        v.titled(r.x, r.y, "icon.flag", "Events");
        let foot = 40.0 * k;
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k - foot);
        let mut rows = Vec::new();
        let now = v.now();
        let blank = String::new;
        if let Some((events, at)) = &self.events {
            if let Some(e) = &events.now {
                let left = remains(e.minutes, now - at).unwrap_or_default();
                let levels = e.levels.trim_start_matches("levels ");
                let levels = levels.trim_start_matches("level ").to_owned();
                rows.push(
                    Row::of([e.title.clone(), e.place.clone(), levels, left])
                        .button(Some("Set Waypoint")),
                );
            }
            if let Some((title, when)) = &events.next {
                let name = if title.is_empty() {
                    "Next event"
                } else {
                    title
                };
                let when = sentence(&when_since(when, now - at));
                rows.push(Row::of([name.to_owned(), blank(), blank(), when]).tone(3, Tone::Dim));
            }
            if rows.is_empty() && !events.note.is_empty() {
                rows.push(Row::of([events.note.clone()]).tone(0, Tone::Dim));
            }
        }
        if let Some((f, _)) = &self.festivals {
            for on in &f.running {
                let name = sentence(&on.name);
                rows.push(Row::of([name, blank(), blank(), through(on.through)]));
            }
            if let Some((name, days)) = &f.next {
                let when = match days {
                    0 => "Begins today".to_owned(),
                    1 => "Begins tomorrow".to_owned(),
                    n => format!("Begins in {n} days"),
                };
                rows.push(Row::of([sentence(name), blank(), blank(), when]).tone(3, Tone::Dim));
            }
        }
        let bottom = if rows.is_empty() {
            let well = Rect::new(list.x, list.y, list.w, (60.0 * k).min(list.h));
            if self.events.is_some() && self.festivals.is_some() {
                table::empty(v, well, "No event is running.");
            } else {
                kit::well(v.p, well);
                let key = if self.events.is_none() {
                    (&EVENTS, 0)
                } else {
                    (&FESTIVAL, 0)
                };
                v.unread(key, well);
            }
            well.bottom()
        } else {
            let columns = [
                Column("Event", 0.0, Align::Left),
                Column("Place", 104.0, Align::Left),
                Column("Levels", 64.0, Align::Left),
                Column("Time", 200.0, Align::Left),
            ];
            let mut scroll = self.events_scroll;
            let (bottom, pressed) =
                table::draw(v, &columns, &rows, &mut scroll, &mut self.controls, list);
            self.events_scroll = scroll;
            if pressed.is_some() {
                self.waypoint(v);
            }
            bottom
        };
        let says = "Times are in your own time zone. The server tells players only the region a boss rises in.";
        v.para(r.x, bottom + 6.0 * k, r.w, says);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_counts_down_from_when_it_was_read() {
        assert_eq!(span(2 * 3600 + 48 * 60 + 5), "2h 48m");
        assert_eq!(span(26 * 3600), "1d 2h");
        assert_eq!(span(30), "less than a minute");
        assert_eq!(
            remains(Some(24), 125.0).as_deref(),
            Some("About 22 minutes remain")
        );
        assert_eq!(remains(Some(2), 600.0).as_deref(), Some("Its time is up"));
        assert_eq!(remains(None, 0.0), None);
        assert_eq!(
            when_since("in about 40 minutes", 120.0),
            "in about 38 minutes"
        );
        assert_eq!(when_since("in about 3 hours", 120.0), "in about 3 hours");
        assert_eq!(when_since("in about 5 minutes", 900.0), "any moment now");
        assert_eq!(through((1, 1)), "Through January 1");
        assert_eq!(through((0, 9)), "");
    }
}
