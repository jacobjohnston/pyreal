//! The Quests page: the quests Conquest itself lists with `/myquests`. The shared journal reads
//! the answer into its timers, which the page shows.

use pyreal_client_contract::journal::{my_quests_line, short_time, MyQuestsLine, QuestTimerView};

use super::super::asks::Want;
use super::super::shell::{bar_room, View, GOLD, GREEN};
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::quiet::ServerAsk;

const FIND_FIELD: u32 = 0x0D58_0011;
/// A row's height, in layout units.
const ROW: f32 = 21.0;

pub static ASK: ServerAsk = ServerAsk {
    key: "quests",
    reads: "Reading your quests",
    commands: &["/myquests"],
    aliases: &[],
    give_up: 10.0,
    rest: 60.0,
    answers: |text, _, _| match my_quests_line(text) {
        Some(MyQuestsLine::Quest { .. }) => Some(false),
        Some(_) => Some(true),
        // Asked for again within its minute.
        None => text.starts_with("[MyQuests] ").then_some(true),
    },
};

/// Whether an answer lists the quests, or says there are none.
#[must_use]
pub fn read(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        matches!(
            my_quests_line(l),
            Some(MyQuestsLine::Quest { .. } | MyQuestsLine::Empty)
        )
    })
}

/// Whether a quest can be done again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Ready,
    /// Seconds until it can.
    In(f64),
    /// Done as often as it can be.
    Done,
}

impl Status {
    /// In words, with its colour where it has one.
    #[must_use]
    pub fn says(self) -> (String, Option<u32>) {
        match self {
            Self::Ready => ("Ready".to_owned(), Some(GREEN)),
            Self::In(seconds) => (format!("In {}", short_time(seconds)), Some(GOLD)),
            Self::Done => ("Done".to_owned(), None),
        }
    }
}

/// Which quests the page shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Ready,
    Waiting,
    Done,
}

impl Filter {
    #[must_use]
    pub const fn takes(self, status: Status) -> bool {
        matches!(
            (self, status),
            (Self::All, _)
                | (Self::Ready, Status::Ready)
                | (Self::Waiting, Status::In(_))
                | (Self::Done, Status::Done)
        )
    }
}

/// One quest.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    /// The name the server keeps it under.
    pub name: String,
    pub solves: u32,
    pub status: Status,
}

/// How `quest` stands at the game's `now`.
#[must_use]
pub fn status(quest: &QuestTimerView, now: f64) -> Status {
    match quest.ready_at {
        None => Status::Done,
        Some(at) if at <= now => Status::Ready,
        Some(at) => Status::In(at - now),
    }
}

/// The quests `filter` takes whose title or name holds `find`: the soonest ready first, then by
/// title.
#[must_use]
pub fn rows(quests: &[QuestTimerView], filter: Filter, find: &str, now: f64) -> Vec<Row> {
    let find = find.trim().to_lowercase();
    let holds = |s: &str| s.to_lowercase().contains(&find);
    let mut rows: Vec<Row> = quests
        .iter()
        .map(|q| Row {
            title: q.title.clone(),
            name: q.name.clone(),
            solves: q.solves,
            status: status(q, now),
        })
        .filter(|r| filter.takes(r.status) && (holds(&r.title) || holds(&r.name)))
        .collect();
    let order = |s: Status| match s {
        Status::Ready => 0.0,
        Status::In(seconds) => seconds,
        Status::Done => f64::INFINITY,
    };
    rows.sort_by(|a, b| {
        order(a.status)
            .total_cmp(&order(b.status))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    rows
}

/// How many quests are ready, on a timer and done for good.
#[must_use]
pub fn counts(quests: &[QuestTimerView], now: f64) -> [usize; 3] {
    let mut counts = [0; 3];
    for q in quests {
        counts[match status(q, now) {
            Status::Ready => 0,
            Status::In(_) => 1,
            Status::Done => 2,
        }] += 1;
    }
    counts
}

/// The page: which quests it shows.
#[derive(Debug, Default)]
pub struct Quests {
    /// When the journal last read them, on the wall clock.
    pub known: Option<u64>,
    pub filter: Filter,
    pub find: String,
    scroll: f32,
    /// The rows shown this frame, and the filters' buttons, for tests.
    pub rows_drawn: Vec<String>,
    pub filters_drawn: Vec<(Filter, Rect)>,
}

impl Quests {
    pub fn draw(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let now = v.state.clock;
        let quests = &v.state.journal.quests;
        let [ready, waiting, done] = counts(quests, now);
        self.rows_drawn.clear();
        self.filters_drawn.clear();
        let mut x = v.strip.x;
        for (filter, label) in [
            (Filter::All, format!("All {}", quests.len())),
            (Filter::Ready, format!("Ready {ready}")),
            (Filter::Waiting, format!("On a Timer {waiting}")),
            (Filter::Done, format!("Done {done}")),
        ] {
            let w = kit::button_label_width(v.p, &label) + 22.0 * k;
            let b = Rect::new(x, v.strip.y, w, 24.0 * k);
            x = b.right() + 6.0 * k;
            self.filters_drawn.push((filter, b));
            let on = self.filter == filter;
            if kit::button_lit(v.p, v.ctx, b, &label, true, on) && !on {
                self.filter = filter;
                self.scroll = 0.0;
            }
        }
        let label = "Find";
        let dim = v.st.dim;
        let lw = v.p.measure(&dim, label) + 8.0 * k;
        v.p.text_in(&dim, Rect::new(r.x, r.y, lw, 24.0 * k), Align::Left, label);
        let field = Rect::new(r.x + lw, r.y, 260.0 * k, 24.0 * k);
        kit::text_box(v.p, v.ctx, field, &mut self.find, v.typing, FIND_FIELD);
        let says = "The quests the server lists for you, by when you can do them again.";
        let at = Rect::new(
            field.right() + 16.0 * k,
            r.y,
            r.right() - field.right() - 16.0 * k,
            24.0 * k,
        );
        v.cut(&dim, at, Align::Right, says);
        let top = field.bottom() + 8.0 * k;
        self.list(v, Rect::new(r.x, top, r.w, r.bottom() - top));
    }

    fn list(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        let row_h = ROW * k;
        kit::well(v.p, r);
        if self.known.is_none() && v.unread(Want::new(&ASK).key(), r) {
            return;
        }
        let state = v.state;
        let rows = rows(&state.journal.quests, self.filter, &self.find, state.clock);
        if rows.is_empty() {
            let says = if state.journal.quests.is_empty() {
                "The server lists no quests for you yet."
            } else {
                "No quest here matches."
            };
            v.cut(&st.dim, r, Align::Centre, says);
            return;
        }
        let inner = Rect::new(r.x + 8.0 * k, r.y + 4.0 * k, r.w - 16.0 * k, r.h - 8.0 * k);
        let area = Rect::new(inner.x, inner.y + row_h, inner.w, inner.h - row_h);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of quests.
        let content = row_h * rows.len() as f32;
        let offset = kit::scroll(v.p, v.ctx, area, content, &mut self.scroll);
        let w = inner.w - bar_room(v.p, area, content);
        let cells = |y: f32| {
            [
                Rect::new(inner.x + 4.0 * k, y, w * 0.6, row_h),
                Rect::new(inner.x + w * 0.62, y, w * 0.14, row_h),
                Rect::new(inner.x + w * 0.8, y, w * 0.2, row_h),
            ]
        };
        let [quest, times, status] = cells(inner.y);
        v.p.text_in(&st.small, quest, Align::Left, "Quest");
        v.p.text_in(&st.small, times, Align::Right, "Times Done");
        v.p.text_in(&st.small, status, Align::Left, "Status");
        v.p.list.push_clip(area);
        let mut y = area.y - offset;
        for (i, row) in rows.iter().enumerate() {
            if y + row_h > area.y && y < area.bottom() {
                if i % 2 == 0 {
                    v.p.fill(Rect::new(inner.x, y, w, row_h), 0x10FF_FFFF);
                }
                let [quest, times, status] = cells(y);
                let (says, colour) = row.status.says();
                v.cut(&st.text, quest, Align::Left, &row.title);
                if row.title != row.name && v.ctx.over_quiet(&quest) && v.ctx.over_quiet(&area) {
                    let name = format!("The server's name for it is {}.", row.name);
                    *v.tip = Some((row.title.clone(), vec![name]));
                }
                v.p.text_in(&st.text, times, Align::Right, &row.solves.to_string());
                let style = colour.map_or(st.dim, |c| st.text.colour(c));
                v.p.text_in(&style, status, Align::Left, &says);
                self.rows_drawn.push(format!("{} | {says}", row.title));
            }
            y += row_h;
        }
        v.p.list.pop_clip();
    }
}
