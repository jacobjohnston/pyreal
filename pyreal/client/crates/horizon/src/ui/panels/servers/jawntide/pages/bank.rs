//! The Bank page: the shared bank form, and around it the vendor switches, the richest banks and
//! the account's recent entries.

use super::{commas, empty, own_row, table, ROW};
use crate::chat_settings::civil_date;
use crate::draw::Rect;
use crate::ui::kit;
use crate::ui::paint::Align;
use crate::ui::panels::dreamweave::mule::when;
use crate::ui::panels::servers::asks::Want;
use crate::ui::panels::servers::jawntide::bank::{
    sales_command, Entry, Purchases, CURRENCIES, LOG, RANKED, RICHEST,
};
use crate::ui::panels::servers::jawntide::JawnTide;
use crate::ui::panels::servers::shell::View;

/// The room the shared form takes at the page's right, over the recent entries.
const FORM_H: f32 = 300.0;
const PURCHASES: u32 = 0x0D59_0001;

const ENTRIES: [super::Column; 4] = [
    ("Time", 0.8, Align::Left),
    ("Character", 1.1, Align::Left),
    ("What", 1.3, Align::Left),
    ("Amount", 1.9, Align::Right),
];
const RICH: [super::Column; 3] = [
    ("Rank", 0.4, Align::Right),
    ("Name", 1.4, Align::Left),
    ("Banked", 1.2, Align::Right),
];

/// When an entry was made, in seconds since 1970: the latest such day up to `wall`, as the log
/// gives no year.
fn made(e: &Entry, wall: i64) -> i64 {
    let today = wall.div_euclid(86_400) + 1;
    let day = (0..=366).map(|n| today - n).find(|d| {
        let (_, month, day) = civil_date(*d);
        (month, day) == (e.month, e.day)
    });
    day.unwrap_or(today) * 86_400 + i64::from(e.hour * 3600 + e.minute * 60)
}

/// The day of `at`, a local time: `Dec 24`.
fn day_of(at: i64) -> String {
    // Two days on, it is said by its date alone.
    when(at, at + 2 * 86_400, 0)
}

impl JawnTide {
    pub(in super::super) fn bank_page(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        // Drawn first: the form's open list lies over them.
        let y = r.y + FORM_H * k + 10.0 * k;
        let x = r.x + r.w * 0.47 + 16.0 * k;
        self.entries(v, Rect::new(x, y, r.right() - x, r.bottom() - y));
        let left = self.bank.form.draw(v, Rect::new(r.x, r.y, r.w, FORM_H * k));
        let left = Rect::new(left.x, left.y, left.w, r.bottom() - left.y);
        let lists = self.ui.lists.begin(v);
        let y = self.vendors(v, left);
        self.richest_banks(v, Rect::new(left.x, y, left.w, left.bottom() - y));
        self.ui.lists.end(v, lists);
    }

    /// The two vendor switches from `r`'s top; where they end.
    fn vendors(&mut self, v: &mut View<'_, '_, '_>, r: Rect) -> f32 {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "icon.stamp", "At Vendors");
        let mut y = r.y + 24.0 * k;
        let row = Rect::new(r.x, y, r.w, 22.0 * k);
        let label = "Put What I Sell For in the Bank";
        self.ui.controls.push((label.to_owned(), row));
        if let Some(on) = self.bank.sales {
            if let Some(on) = kit::check_row(v.p, v.ctx, row, on, &st.text, label) {
                v.say(sales_command(on).to_owned());
            }
        } else {
            kit::check_row_greyed(v.p, row, false, &st.text, label);
        }
        y = row.bottom() + 4.0 * k;
        let row = Rect::new(r.x, y, r.w * 0.46, 24.0 * k);
        v.cut(&st.text, row, Align::Left, "When My Pack Is Short");
        let anchor = Rect::new(
            row.right() + 6.0 * k,
            y,
            r.right() - row.right() - 6.0 * k,
            row.h,
        );
        if let Some(how) = self.bank.purchases {
            let names = Purchases::ALL.map(Purchases::label);
            let at = Purchases::ALL.iter().position(|p| *p == how).unwrap_or(0);
            let picked = self.ui.lists.choice(v, PURCHASES, anchor, &names, at);
            if let Some(how) = picked.and_then(|i| Purchases::ALL.get(i)) {
                v.say(how.command().to_owned());
            }
        } else {
            kit::dropdown_box(v.p, v.ctx, anchor, "Not read yet", false, false);
        }
        anchor.bottom() + 10.0 * k
    }

    fn richest_banks(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "icon.crown", "Richest Banks");
        let row = Rect::new(r.x, r.y + 23.0 * k, r.w, 20.0 * k);
        let names: Vec<&str> = CURRENCIES[..RANKED].iter().map(|c| c.name).collect();
        let picked = kit::radios(v.p, v.ctx, row, &names, Some(self.bank.board));
        if let Some(i) = picked.filter(|i| *i != self.bank.board) {
            self.bank.board = i;
            self.bank.board_scroll = 0.0;
            let now = v.now();
            v.asks.want_instead(Want::of(&RICHEST, i), now);
        }
        let y = row.bottom() + 4.0 * k;
        let list = Rect::new(r.x, y, r.w, r.bottom() - y);
        let bank = &mut self.bank;
        let Some(rows) = &bank.richest[bank.board] else {
            kit::well(v.p, list);
            v.unread((&RICHEST, bank.board), list);
            return;
        };
        if rows.is_empty() {
            empty(v, list, "Nobody has any in the bank yet.");
            return;
        }
        let you = v.state.name.as_str();
        let count = (rows.len(), ROW * k);
        table(
            v,
            list,
            &RICH,
            count,
            &mut bank.board_scroll,
            &mut |v, i, c, _| {
                if rows[i].name == you {
                    own_row(v, c);
                }
                v.p.text_in(&st.dim, c[0], Align::Right, &rows[i].rank.to_string());
                v.cut(&st.text, c[1], Align::Left, &rows[i].name);
                v.cut(&st.text, c[2], Align::Right, &commas(rows[i].amount));
            },
        );
    }

    fn entries(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        let k = v.k();
        let st = v.st;
        v.titled(r.x, r.y, "icon.scroll", "Recent Entries");
        let list = Rect::new(r.x, r.y + 24.0 * k, r.w, r.h - 24.0 * k);
        let Some(log) = &self.bank.log else {
            kit::well(v.p, list);
            v.unread((&LOG, 0), list);
            return;
        };
        if log.is_empty() {
            empty(v, list, "Your bank has no history yet.");
            return;
        }
        let wall = i64::try_from(v.state.wall).unwrap_or(0);
        let offset = i64::from(v.state.utc_offset);
        let rows = (log.len(), ROW * k);
        table(
            v,
            list,
            &ENTRIES,
            rows,
            &mut self.bank.log_scroll,
            &mut |v, i, c, _| {
                let e = &log[i];
                let at = made(e, wall);
                let time = when(at, wall, offset);
                // Before today it is the date alone, for the column's room; the hover has the time.
                let short = time
                    .strip_prefix("Today ")
                    .map_or_else(|| day_of(at + offset), str::to_owned);
                v.p.text_in(&st.small, c[0], Align::Left, &short);
                v.cut(&st.text, c[1], Align::Left, &e.who);
                v.cut(&st.text, c[2], Align::Left, &e.label());
                let plus = if e.amount > 0 { "+" } else { "" };
                let amount = format!("{plus}{} {}", commas(e.amount), e.currency);
                v.cut(&st.text, c[3], Align::Right, &amount);
                let row = Rect::new(c[0].x, c[0].y, c[3].right() - c[0].x, c[0].h);
                if v.ctx.over_quiet(&row) && v.ctx.over_quiet(&list) {
                    let lines = vec![
                        format!("{}: {amount}", e.who),
                        format!("Balance after: {} {}", commas(e.balance), e.currency),
                        time,
                    ];
                    *v.tip = Some((e.label(), lines));
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{made, Entry};

    #[test]
    fn an_entry_s_day_is_its_latest_one() {
        let e = |month, day, hour, minute| Entry {
            month,
            day,
            hour,
            minute,
            who: String::new(),
            what: String::new(),
            amount: 1,
            currency: String::new(),
            balance: 0,
        };
        // 2026-12-25 01:00 UTC.
        let wall = 1_798_160_400;
        assert_eq!(made(&e(12, 25, 0, 30), wall), wall - 1_800);
        assert_eq!(made(&e(12, 24, 23, 0), wall), wall - 7_200);
        let january = made(&e(1, 2, 1, 0), wall);
        assert_eq!(
            (wall - january) / 86_400,
            357,
            "this year's, not next year's"
        );
    }
}
