//! The PK page: the renown ladder, the bounties and the Shadow Shrines, each there only while the
//! server says it is on. A bounty is put to the player before its pyreals leave the pack: the
//! server takes them at once and asks nothing.

use super::super::asks::{Asks, Want};
use super::super::bank::amount;
use super::super::finder::name;
use super::super::shell::{ago, Card, Press, View, GOLD, GREEN, RED};
use super::super::Page;
use super::pk::{self, Board, Bounties, BountySaid, Ladder, Open, Shrines};
use super::table::{self, Column, Row, Tone};
use super::{bosses, place, sentence, BOUNTIES, LADDER, PK_BOARD, PK_PAGE, SHRINES};
use crate::draw::Rect;
use crate::ui::hud::grouped;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

const NAME_FIELD: u32 = 0x0D58_0102;
const PYREALS_FIELD: u32 = 0x0D58_0103;

/// A view of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shown {
    #[default]
    Renown,
    Bounties,
    Shrines,
}

impl Shown {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Renown, "Renown"),
        (Self::Bounties, "Bounties"),
        (Self::Shrines, "Shrines"),
    ];

    fn ask(self) -> &'static ServerAsk {
        match self {
            Self::Renown => &LADDER,
            Self::Bounties => &BOUNTIES,
            Self::Shrines => &SHRINES,
        }
    }
}

/// A change to a bounty, put to the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Post { on: String, pyreals: u64 },
    Withdraw { on: String },
}

impl Change {
    fn command(&self) -> String {
        match self {
            Self::Post { on, pyreals } => format!("/bounty post {on} {pyreals}"),
            Self::Withdraw { on } => format!("/bounty cancel {on}"),
        }
    }

    fn question(&self) -> String {
        match self {
            Self::Post { on, pyreals } => format!(
                "Put {} pyreals on {on}? They leave your pack now, and the server keeps part of them as a fee.",
                grouped(*pyreals)
            ),
            Self::Withdraw { on } => {
                format!("Withdraw your bounty on {on}? Half of it comes back to you.")
            }
        }
    }
}

/// What is read of player killing, and the bounty being written.
#[derive(Debug, Default)]
pub struct Pk {
    open: Open,
    pub shown: Shown,
    ladder: Option<Board<Ladder>>,
    bounties: Option<Board<Bounties>>,
    shrines: Option<Board<Shrines>>,
    /// The player killer named, and the pyreals typed.
    pub on: String,
    pub pyreals: String,
    /// The change put to the player.
    pub asking: Option<Change>,
    /// The server's last word on a bounty, and whether it refused.
    said: Option<(String, bool)>,
    scroll: f32,
}

impl Pk {
    /// Whether the server has any of the page's views on.
    #[must_use]
    pub const fn any(&self) -> bool {
        self.open.ladder || self.open.bounties || self.open.shrines
    }

    const fn has(&self, shown: Shown) -> bool {
        match shown {
            Shown::Renown => self.open.ladder,
            Shown::Bounties => self.open.bounties,
            Shown::Shrines => self.open.shrines,
        }
    }

    /// The view to show: the chosen one, or the first that is on.
    fn view(&self) -> Option<Shown> {
        let on = |s: &Shown| self.has(*s);
        Some(self.shown)
            .filter(on)
            .or_else(|| Shown::ALL.iter().map(|(s, _)| *s).find(on))
    }

    /// What the page is read with.
    pub(super) fn want(&self) -> Option<Want> {
        self.view().map(|s| Want::new(s.ask()))
    }

    pub(super) fn answered(&mut self, ask: &'static ServerAsk, lines: &[String]) -> bool {
        if *ask == PK_BOARD {
            let read = pk::read_open(lines);
            self.open = read.unwrap_or(self.open);
            return read.is_some();
        }
        if *ask == LADDER {
            let read = pk::read_ladder(lines);
            let some = read.is_some();
            self.ladder = read.or_else(|| self.ladder.take());
            return some;
        }
        if *ask == BOUNTIES {
            let read = pk::read_bounties(lines);
            let some = read.is_some();
            self.bounties = read.or_else(|| self.bounties.take());
            return some;
        }
        let read = pk::read_shrines(lines);
        let some = read.is_some();
        self.shrines = read.or_else(|| self.shrines.take());
        some
    }

    pub(super) fn hear(&mut self, text: &str, now: f64, asks: &mut Asks) {
        let Some(said) = pk::bounty_said(text) else {
            return;
        };
        let refused = matches!(said, BountySaid::Refused(_));
        self.said = Some((text.replace("@bounty", "/bounty"), refused));
        if !refused {
            asks.after_change(Want::new(&BOUNTIES), now);
        }
    }

    pub(super) fn card(&self, asks: &Asks, now: f64) -> Card {
        let card = Card {
            title: "PK",
            mark: "icon.target",
            buttons: vec![("Open PK", Press::Go(Page::Own(PK_PAGE)))],
            ..Card::default()
        };
        if !self.open.ladder {
            let owed = match &self.bounties {
                Some(Board::Open(b)) if b.owed > 0 => Some(b.owed),
                _ => None,
            };
            return Card {
                rows: owed
                    .map(|n| ("Owed to you".to_owned(), grouped(n)))
                    .into_iter()
                    .collect(),
                note: Some("See the bounties and the Shadow Shrines.".into()),
                ..card
            };
        }
        let (Some(Board::Open(l)), Some(at)) = (&self.ladder, asks.read_at((&LADDER, 0))) else {
            return Card {
                note: Some("Not read yet".into()),
                ..card
            };
        };
        let note = Some(format!("Updated {}", ago(now - at)));
        let Some(you) = &l.you else {
            return Card {
                big: Some("No renown".into()),
                rows: vec![(l.season.clone(), String::new())],
                note,
                ..card
            };
        };
        Card {
            big: Some(
                you.rank
                    .map_or_else(|| "Unranked".to_owned(), |n| format!("Rank {n}")),
            ),
            rows: vec![
                ("Renown".into(), signed(you.renown)),
                (
                    "Kills and deaths".into(),
                    format!("{} and {}", grouped(you.kills), grouped(you.deaths)),
                ),
            ],
            note,
            ..card
        }
    }

    pub(super) fn draw(
        &mut self,
        v: &mut View<'_, '_, '_>,
        you: &str,
        offset: i64,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let k = v.k();
        let Some(mut shown) = self.view() else {
            return;
        };
        // The views that are on, along the Refresh strip.
        let mut x = v.strip.x;
        let open = Shown::ALL.map(|(s, l)| (s, l, self.has(s)));
        for (view, label, _) in open.into_iter().filter(|o| o.2) {
            let w = (kit::button_label_width(v.p, label) + 24.0 * k).max(84.0 * k);
            let b = Rect::new(x, v.strip.y, w, 24.0 * k);
            x = b.right() + 6.0 * k;
            controls.push((label.to_owned(), b));
            if kit::button_lit(v.p, v.ctx, b, label, true, view == shown) && view != shown {
                shown = view;
                self.scroll = 0.0;
                self.asking = None;
                v.want(Want::new(view.ask()));
            }
        }
        self.shown = shown;
        let (read, off) = match shown {
            Shown::Renown => (self.ladder.is_some(), self.ladder == Some(Board::Off)),
            Shown::Bounties => (self.bounties.is_some(), self.bounties == Some(Board::Off)),
            Shown::Shrines => (self.shrines.is_some(), self.shrines == Some(Board::Off)),
        };
        if !read || off {
            let well = Rect::new(r.x, r.y, r.w, (90.0 * k).min(r.h));
            if off {
                let says = match shown {
                    Shown::Renown => "The renown ladder is switched off on this server.",
                    Shown::Bounties => "The bounty board is switched off on this server.",
                    Shown::Shrines => "The Shadow Shrines are switched off on this server.",
                };
                table::empty(v, well, says);
            } else {
                kit::well(v.p, well);
                v.unread((shown.ask(), 0), well);
            }
            return;
        }
        match shown {
            Shown::Renown => self.renown(v, you, controls, r),
            Shown::Bounties => self.bounty_board(v, controls, r),
            Shown::Shrines => self.shrine_list(v, offset, controls, r),
        }
    }

    fn renown(
        &mut self,
        v: &mut View<'_, '_, '_>,
        you: &str,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let Some(Board::Open(l)) = &self.ladder else {
            return;
        };
        let k = v.k();
        v.titled(r.x, r.y, "menu.allegiance", &l.season);
        let under = 24.0 * k + (table::height(1) + 12.0) * k;
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k - under);
        let bottom = if l.rows.is_empty() {
            let well = Rect::new(list.x, list.y, list.w, (90.0 * k).min(list.h));
            table::empty(
                v,
                well,
                "No player killer has earned renown yet this season.",
            );
            well.bottom()
        } else {
            let rows: Vec<Row> = l
                .rows
                .iter()
                .map(|x| Row {
                    yours: x.name == you,
                    ..Row::of([
                        x.rank.to_string(),
                        x.name.clone(),
                        signed(x.renown),
                        grouped(x.kills),
                        grouped(x.streak),
                        if x.wanted { "Wanted" } else { "" }.to_owned(),
                    ])
                    .tone(0, Tone::Dim)
                    .tone(5, Tone::Of(RED))
                })
                .collect();
            let columns = [
                Column("Rank", 40.0, Align::Right),
                Column("Name", 0.0, Align::Left),
                Column("Renown", 90.0, Align::Right),
                Column("Kills", 70.0, Align::Right),
                Column("Streak", 60.0, Align::Right),
                Column("", 70.0, Align::Right),
            ];
            table::draw(v, &columns, &rows, &mut self.scroll, controls, list).0
        };
        let y = bottom + 12.0 * k;
        v.titled(r.x, y, "menu.character", "Your Standing");
        let list = Rect::new(r.x, y + 24.0 * k, r.w, table::height(1) * k);
        let Some(s) = &l.you else {
            table::empty(v, list, "You have no renown this season yet.");
            return;
        };
        let rank = s.rank.map_or_else(|| "None".to_owned(), |n| n.to_string());
        let row = Row {
            yours: true,
            ..Row::of([
                rank,
                you.to_owned(),
                signed(s.renown),
                grouped(s.kills),
                grouped(s.deaths),
                grouped(s.streak),
                grouped(s.best),
                grouped(s.infamy),
            ])
        };
        let columns = [
            Column("Rank", 40.0, Align::Right),
            Column("Name", 0.0, Align::Left),
            Column("Renown", 70.0, Align::Right),
            Column("Kills", 56.0, Align::Right),
            Column("Deaths", 56.0, Align::Right),
            Column("Streak", 56.0, Align::Right),
            Column("Best Streak", 76.0, Align::Right),
            Column("Infamy", 56.0, Align::Right),
        ];
        table::draw(v, &columns, &[row], &mut 0.0, controls, list);
    }

    fn bounty_board(
        &mut self,
        v: &mut View<'_, '_, '_>,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let Some(Board::Open(b)) = &self.bounties else {
            return;
        };
        let k = v.k();
        let mut y = r.y;
        if b.owed > 0 {
            let at = Rect::new(r.x, y, r.w, 32.0 * k);
            let says = format!("You are owed {} pyreals.", grouped(b.owed));
            table::bar(v, at, GREEN, &says);
            let place = (at.right() - 6.0 * k, at.y + 4.0 * k);
            if table::button(v, place, true, "Collect", true, controls).0 {
                v.say("/bounty collect".to_owned());
            }
            y = at.bottom() + 10.0 * k;
        }
        v.titled(r.x, y, "icon.target", "Standing Bounties");
        y += 24.0 * k;
        let form = 150.0 * k;
        let list = Rect::new(r.x, y, r.w, (r.bottom() - y - form).max(0.0));
        let bottom = if b.rows.is_empty() {
            let well = Rect::new(list.x, list.y, list.w, (60.0 * k).min(list.h));
            table::empty(v, well, "No bounties stand.");
            well.bottom()
        } else {
            let rows: Vec<Row> = b
                .rows
                .iter()
                .map(|x| {
                    Row::of([
                        x.name.clone(),
                        x.level.to_string(),
                        format!("{} pyreals", grouped(x.pyreals)),
                        x.posters.to_string(),
                    ])
                })
                .collect();
            let columns = [
                Column("Name", 0.0, Align::Left),
                Column("Level", 60.0, Align::Right),
                Column("Bounty", 170.0, Align::Right),
                Column("Posters", 70.0, Align::Right),
            ];
            table::draw(v, &columns, &rows, &mut self.scroll, controls, list).0
        };
        self.form(v, controls, Rect::new(r.x, bottom + 12.0 * k, r.w, form));
    }

    /// The change the form holds, for posting or withdrawing.
    fn change(&self, post: bool) -> Option<Change> {
        let on = name(&self.on);
        if on.is_empty() {
            return None;
        }
        if !post {
            return Some(Change::Withdraw { on });
        }
        let pyreals = u64::try_from(amount(&self.pyreals)?).ok()?;
        Some(Change::Post { on, pyreals })
    }

    fn form(&mut self, v: &mut View<'_, '_, '_>, controls: &mut Vec<(String, Rect)>, r: Rect) {
        let k = v.k();
        let field_h = 24.0 * k;
        v.titled(r.x, r.y, "icon.quill", "Your Bounty");
        let y = r.y + 26.0 * k;
        let mut x = r.x;
        let mut field = |v: &mut View<'_, '_, '_>, label: &str, w: f32| {
            let style = v.st.dim;
            let label_w = v.p.measure(&style, label);
            v.p.text_in(
                &style,
                Rect::new(x, y, label_w, field_h),
                Align::Left,
                label,
            );
            let at = Rect::new(x + label_w + 8.0 * k, y, w * k, field_h);
            x = at.right() + 12.0 * k;
            at
        };
        let on = field(v, "Player Killer", 170.0);
        let pyreals = field(v, "Pyreals", 100.0);
        kit::text_box(v.p, v.ctx, on, &mut self.on, v.typing, NAME_FIELD);
        kit::text_box_aligned(
            v.p,
            v.ctx,
            pyreals,
            &mut self.pyreals,
            v.typing,
            PYREALS_FIELD,
            Align::Right,
        );
        // A change edited after it was put to the player is no longer the one they were asked.
        if let Some(asked) = &self.asking {
            let post = matches!(asked, Change::Post { .. });
            if self.change(post).as_ref() != Some(asked) {
                self.asking = None;
            }
        }
        for post in [true, false] {
            let change = self.change(post);
            let label = if post {
                "Post Bounty"
            } else {
                "Withdraw Bounty"
            };
            let may = change.is_some() && self.asking.is_none();
            let (pressed, b) = table::button(v, (x, y), false, label, may, controls);
            x = b.right() + 8.0 * k;
            if pressed {
                self.asking = change;
                self.said = None;
            }
        }
        let y = y + field_h + 8.0 * k;
        if let Some(change) = self.asking.clone() {
            self.ask(v, controls, &change, Rect::new(r.x, y, r.w, 62.0 * k));
            return;
        }
        let y = if let Some((said, refused)) = &self.said {
            let at = Rect::new(r.x, y, r.w, 24.0 * k);
            table::bar(v, at, if *refused { RED } else { GREEN }, said);
            at.bottom() + 6.0 * k
        } else {
            y
        };
        let says = "Pyreals come from your pack. When you withdraw a bounty, half of it comes back to you.";
        v.para(r.x, y, r.w, says);
    }

    /// Puts `change` to the player in `r`.
    fn ask(
        &mut self,
        v: &mut View<'_, '_, '_>,
        controls: &mut Vec<(String, Rect)>,
        change: &Change,
        r: Rect,
    ) {
        let k = v.k();
        v.p.fill(r, 0x18FF_FFFF);
        v.p.fill(Rect::new(r.x, r.y, 2.0 * k, r.h), GOLD);
        let style = v.st.text;
        let words = Rect::new(r.x + 10.0 * k, r.y + 4.0 * k, r.w - 16.0 * k, 22.0 * k);
        v.cut(&style, words, Align::Left, &change.question());
        let y = r.bottom() - 30.0 * k;
        // Named apart from the form's own button, which it stands under.
        let yes = match change {
            Change::Post { pyreals, .. } => format!("Post {} Pyreals", grouped(*pyreals)),
            Change::Withdraw { .. } => "Withdraw It".to_owned(),
        };
        let (sends, b) = table::button(v, (words.x, y), false, &yes, true, controls);
        let at = (b.right() + 8.0 * k, y);
        let (cancels, _) = table::button(v, at, false, "Cancel", true, controls);
        if sends {
            v.say(change.command());
            self.pyreals.clear();
        }
        if sends || cancels {
            self.asking = None;
        }
    }

    fn shrine_list(
        &mut self,
        v: &mut View<'_, '_, '_>,
        offset: i64,
        controls: &mut Vec<(String, Rect)>,
        r: Rect,
    ) {
        let Some(Board::Open(s)) = &self.shrines else {
            return;
        };
        let k = v.k();
        v.titled(r.x, r.y, "icon.crown", "Shadow Shrines");
        let mut places = Vec::new();
        let rows: Vec<Row> = s
            .shrines
            .iter()
            .map(|x| {
                let (words, at) = shrine_place(&x.place);
                places.push(at);
                let (holder, left) = match &x.held {
                    Some((by, 1)) => (by.clone(), "1 hour".to_owned()),
                    Some((by, h)) => (by.clone(), format!("{h} hours")),
                    None => ("Unclaimed".to_owned(), String::new()),
                };
                let now = match &x.attuning {
                    Some((by, true)) => format!("Contested: {by} is attuning it"),
                    Some((by, false)) => format!("{by} is attuning it"),
                    None => String::new(),
                };
                let contested = matches!(&x.attuning, Some((_, true)));
                let row = Row::of([shrine_name(&x.name), words, holder, left, now])
                    .button(at.is_some().then_some("Set Waypoint"));
                let row = if x.held.is_none() {
                    row.tone(2, Tone::Dim)
                } else {
                    row
                };
                row.tone(
                    4,
                    if contested {
                        Tone::Of(RED)
                    } else {
                        Tone::Plain
                    },
                )
            })
            .collect();
        let columns = [
            Column("Shrine", 120.0, Align::Left),
            Column("Place", 104.0, Align::Left),
            Column("Held By", 140.0, Align::Left),
            Column("Time Left", 64.0, Align::Left),
            Column("Now", 0.0, Align::Left),
        ];
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 100.0 * k);
        let (bottom, pressed) = table::draw(v, &columns, &rows, &mut self.scroll, controls, list);
        if let Some(at) = pressed.and_then(|i| places.get(i).copied().flatten()) {
            v.out.waypoint_to = Some(at);
        }
        let mut y = bottom + 8.0 * k;
        if let Some((n, percent)) = &s.yours {
            let end = if *n == 1 { "" } else { "s" };
            let says = format!(
                "Your allegiance holds {n} shrine{end}, for {percent}% more experience from creatures."
            );
            let at = Rect::new(r.x, y, r.w, 26.0 * k);
            table::bar(v, at, GREEN, &says);
            y = at.bottom() + 6.0 * k;
        }
        if let Some(hour) = s.asleep_until {
            let wakes = bosses::clock(i64::from(hour) * 3600 + offset);
            let says = format!("The shrines sleep until {wakes} in your own time zone.");
            let at = Rect::new(r.x, y, r.w, 26.0 * k);
            table::bar(v, at, GOLD, &says);
        }
    }
}

/// `Zombie Castle` for `Shadow Shrine of Zombie Castle`.
fn shrine_name(whole: &str) -> String {
    let of = whole.strip_prefix("Shadow Shrine of ").unwrap_or(whole);
    sentence(of.strip_prefix("the ").unwrap_or(of))
}

/// The coordinates in the server's `Zombie Castle, 45.2S 39.1E`, as the game writes them, and as a
/// place; the server's own words where it gives none.
fn shrine_place(whole: &str) -> (String, Option<(f64, f64)>) {
    let last = whole.rsplit(", ").next().unwrap_or(whole);
    match place(last) {
        Some(at) => (last.replacen(' ', ", ", 1), Some(at)),
        None => (sentence(whole), None),
    }
}

fn signed(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    format!("{sign}{}", grouped(n.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn only_the_views_that_are_on_are_there_and_the_first_is_shown() {
        let mut pk = Pk::default();
        assert!(!pk.any() && pk.want().is_none());
        assert!(pk.answered(
            &PK_BOARD,
            &lines(&[
                "@bounty lists the bounties.",
                "@shrines shows who holds the Shadow Shrines.",
            ])
        ));
        assert!(pk.any());
        assert_eq!(pk.view(), Some(Shown::Bounties), "renown is off");
        pk.shown = Shown::Shrines;
        assert_eq!(pk.view(), Some(Shown::Shrines));
        let off = lines(&["The player-killer board is not open on this world."]);
        assert!(pk.answered(&PK_BOARD, &off) && !pk.any());
        // PK Night alone has no page here.
        let night = lines(&["@pknight shows PK Night: the next spot, or the standings now."]);
        assert!(pk.answered(&PK_BOARD, &night) && !pk.any());
        assert!(!pk.answered(&LADDER, &lines(&["something else"])));
    }

    #[test]
    fn a_bounty_reads_from_the_form_and_goes_as_the_server_takes_it() {
        let mut pk = Pk {
            on: "  Varrick  Thole ".into(),
            pyreals: "100k".into(),
            ..Pk::default()
        };
        let post = pk.change(true).expect("a bounty");
        assert_eq!(post.command(), "/bounty post Varrick Thole 100000");
        assert_eq!(
            post.question(),
            "Put 100,000 pyreals on Varrick Thole? They leave your pack now, and the server keeps part of them as a fee."
        );
        let withdraw = pk.change(false).expect("a withdrawal");
        assert_eq!(withdraw.command(), "/bounty cancel Varrick Thole");
        pk.pyreals = "lots".into();
        assert_eq!(pk.change(true), None);
        pk.on = " ".into();
        assert_eq!(pk.change(false), None);
    }

    #[test]
    fn a_shrine_s_name_and_place_are_shortened_from_the_server_s() {
        assert_eq!(
            shrine_name("Shadow Shrine of the Empyrean Ruin"),
            "Empyrean Ruin"
        );
        assert_eq!(
            shrine_name("Shadow Shrine of Zombie Castle"),
            "Zombie Castle"
        );
        let (words, at) = shrine_place("Zombie Castle, 45.2S 39.1E");
        assert_eq!((words.as_str(), at), ("45.2S, 39.1E", Some((-45.2, 39.1))));
        assert_eq!(
            shrine_place("the old keep"),
            ("The old keep".to_owned(), None)
        );
        assert_eq!(signed(-1250), "-1,250");
    }
}
