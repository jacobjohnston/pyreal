//! The Augs, Society, Titles and Cantrips tabs.

use pyreal_rynth_oracle::augs::{self, GEM_QUESTS, TOTAL_LUMINANCE};
use pyreal_rynth_oracle::cantrips::{self, CantripRow};
use pyreal_rynth_oracle::society::{visible, Standing};
use pyreal_rynth_oracle::titles::{self, Title};
use pyreal_rynth_oracle::{matches_all, terms, time};
use pyreal_rynthai_panel::flat::Entry;
use pyreal_rynthai_panel::theme::fixed;

use super::page::{Column, Page};
use super::{CANTRIP_SEARCH, TITLE_SEARCH};

const PAGE: usize = 40;

/// The Titles tab's own state.
#[derive(Debug, Default)]
pub struct TitlesPage {
    search: String,
    held: bool,
    not_held: bool,
    unavailable: bool,
    page: usize,
}

/// The Cantrips tab's own state: the list is made from the spell table once.
#[derive(Debug, Default)]
pub struct CantripsPage {
    search: String,
    all: Vec<CantripRow>,
    /// The spells the list was made from.
    spells: usize,
}

impl Page<'_, '_, '_, '_> {
    pub fn augs(&mut self) {
        let t = self.t();
        let ints = &self.g.oracle_ints;
        let prop = |id: u32| ints.get(&id).copied().unwrap_or(0);
        if self.o.flags.last_read.is_none() {
            self.line(t.dim, "Quest flags not read yet (press Refresh): gem timers and seer auras show as not done.");
        }
        if self.fold("gem quests", "Augmentation gem quests", true) {
            let columns = [
                Column("Done", 42.0),
                Column("Quest", 0.0),
                Column("Ready in", 100.0),
                Column("Solves", 58.0),
            ];
            let at = self.columns(&columns);
            self.table_head(&columns, &at);
            for (i, q) in GEM_QUESTS.iter().enumerate() {
                let f = self.o.flags.get(&q.flag).cloned();
                let ready = f.as_ref().is_none_or(|f| f.ready(self.o.now));
                let Some((y, click)) = self.table_row(&format!("gem {}", q.flag), i, false) else {
                    continue;
                };
                self.done_cell(&at[0], y, !ready);
                self.cell(&at[1], y, t.text, &q.name);
                let next = f
                    .as_ref()
                    .map_or_else(|| "ready".into(), |f| f.next_available(self.o.now));
                self.cell(&at[2], y, t.text, &next);
                if let Some(f) = &f {
                    self.cell(&at[3], y, t.text, &f.solves.to_string());
                }
                self.row_tip(y, &q.name, &[&q.hint]);
                if click {
                    let status = if ready { "ready" } else { "on cooldown" };
                    self.o
                        .print_entry(&q.name, &q.flag, status, &q.hint, &q.url);
                }
            }
        }
        if self.fold("xp augs", "Experience augmentations", false) {
            self.aug_rows(true, &prop);
        }
        if self.fold("lum augs", "Luminance auras", true) {
            let spent = augs::total_luminance_spent(&prop, &self.o.flags);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a share of a bar.
            let share = spent as f32 / TOTAL_LUMINANCE as f32;
            let says = format!(
                "{} spent of {} ({}%), {} to go",
                time::number(spent),
                time::number(TOTAL_LUMINANCE),
                spent * 100 / TOTAL_LUMINANCE,
                time::number((TOTAL_LUMINANCE - spent).max(0))
            );
            self.bar(share, &says, "");
            self.aug_rows(false, &prop);
        }
    }

    fn aug_rows(&mut self, xp: bool, prop: augs::Props<'_>) {
        let t = self.t();
        let columns = [
            Column("Done", 42.0),
            Column("Have", 48.0),
            Column("Augmentation", 0.0),
            Column("Effect", 0.0),
            Column("Cost", 70.0),
        ];
        let at = self.columns(&columns);
        self.table_head(&columns, &at);
        for (i, a) in augs::ALL.iter().enumerate() {
            if a.is_xp() != xp || a.name == "Blank" {
                continue;
            }
            if a.is_heading() {
                self.section(&a.name);
                continue;
            }
            let name = format!("aug {i} {}", a.name);
            let Some((y, click)) = self.table_row(&name, i, false) else {
                continue;
            };
            if a.is_unknown() {
                self.cell(&at[0], y, t.dim, "?");
            } else {
                self.done_cell(&at[0], y, a.is_complete(prop, &self.o.flags));
                let have = a.count_text(prop, &self.o.flags);
                self.cell(&at[1], y, t.text, &have);
            }
            self.cell(&at[2], y, t.text, &a.name);
            self.cell(&at[3], y, t.text, &a.effect);
            let cost = a.cost_text(prop, &self.o.flags);
            self.cell(&at[4], y, t.text, &cost);
            let unknown = if a.is_unknown() {
                "Asheron's Lesser Benediction is an item, so RynthOracle can't count it."
            } else {
                ""
            };
            self.row_tip(y, &a.name, &[&a.effect, unknown, &a.hint]);
            if click {
                self.o
                    .print_entry(&a.name, &a.flag, &a.effect, &a.hint, &a.url);
            }
        }
    }

    pub fn society(&mut self) {
        let t = self.t();
        let ranks = self
            .g
            .character_info
            .as_ref()
            .map_or([0; 3], |i| i.society_ranks);
        let s = Standing::new(ranks);
        if s.is_member() {
            self.section(&format!("{}: {}", s.society, s.rank_name()));
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a share of a bar.
            let share = s.progress() as f32 / s.rank_max().max(1) as f32;
            let says = format!("{} / {} ribbons", s.progress(), s.rank_max());
            self.bar(share, &says, "");
            let next = s.next_rank_name();
            let to = format!("To {next}");
            let rank = if next.is_empty() {
                ("Rank", "Master (the top rank)".into())
            } else {
                (to.as_str(), format!("{} ribbons", s.ribbons_to_next()))
            };
            let today = if s.daily_limit() > 0 {
                let today = s.ribbons_today(&self.o.flags, self.o.now);
                format!("{today} / {} ribbons", s.daily_limit())
            } else {
                "no daily limit at Master".into()
            };
            self.fields(&[rank, ("Today", today)]);
            if self.o.flags.last_read.is_none() {
                self.line(
                    t.dim,
                    "Read your quest flags (press Refresh) for today's ribbons and quest timers.",
                );
            }
        } else {
            self.line(t.text, "Not in a society.");
        }
        self.section("Quests");
        let columns = [
            Column("Done", 42.0),
            Column("Quest", 0.0),
            Column("Area", 130.0),
            Column("Status", 130.0),
        ];
        let at = self.columns(&columns);
        self.table_head(&columns, &at);
        for (i, q) in visible(s).enumerate() {
            if q.is_blank() {
                self.gap(8.0);
                continue;
            }
            if q.is_heading() {
                self.line(fixed::GOLD, &q.name);
                continue;
            }
            let Some((y, click)) = self.table_row(&format!("society {}", q.name), i, false) else {
                continue;
            };
            let status = q.status(s, &self.o.flags, self.o.now);
            let done = q.is_complete(s, &self.o.flags, self.o.now);
            self.done_cell(&at[0], y, done);
            self.cell(&at[1], y, t.text, &q.name);
            self.cell(&at[2], y, t.dim, &q.area);
            self.cell(&at[3], y, t.text, &status);
            self.row_tip(y, &q.name, &[&q.hint]);
            if click {
                self.o
                    .print_entry(&q.name, &q.flag, &status, &q.hint, &q.url);
            }
        }
    }

    pub fn titles(&mut self) {
        let t = self.t();
        let mine = &self.g.titles;
        let holds = |x: &Title| mine.titles.iter().any(|(id, _)| *id == x.id);
        let known = !mine.titles.is_empty();
        if known {
            let listed = titles::ALL.iter().filter(|x| holds(x)).count();
            let mut says = format!(
                "You hold {} titles ({listed} of the {} listed).",
                mine.titles.len(),
                titles::ALL.len()
            );
            if let Some((_, name)) = mine.titles.iter().find(|(id, _)| *id == mine.display) {
                says.push_str(&format!(" Showing: {name}"));
            }
            self.line(t.text, &says);
        } else {
            self.line(t.dim, "The server hasn't sent this character's titles.");
        }
        let mut p = std::mem::take(&mut self.o.titles_page);
        let was = p.search.clone();
        self.entry(
            "title search",
            TITLE_SEARCH,
            180.0,
            &mut p.search,
            Entry::filter("Search"),
            "Words to find in a title or in where it is earned.",
        );
        let mut changed = was != p.search;
        let mut check = |page: &mut Self, name: &str, label: &str, on: &mut bool| {
            if let Some(v) = page.check(name, label, *on, "") {
                *on = v;
                changed = true;
            }
        };
        if known {
            check(self, "titles held", "Held", &mut p.held);
            check(self, "titles not held", "Not held", &mut p.not_held);
        }
        check(
            self,
            "titles unavailable",
            "Include titles no longer available",
            &mut p.unavailable,
        );
        self.end_row();
        if changed {
            p.page = 0;
        }
        let words = terms(&p.search);
        let by_held = known && p.held != p.not_held;
        let rows: Vec<&Title> = titles::ALL
            .iter()
            .filter(|x| {
                let held = holds(x);
                (p.unavailable || held || !x.unavailable())
                    && (!by_held || held == p.held)
                    && matches_all(&format!("{} {}", x.name, x.group()), &words)
            })
            .collect();
        self.say(t.text, &format!("{} titles", rows.len()));
        let to = self.pager("titles page", p.page, rows.len(), PAGE);
        if to != p.page || changed {
            self.scroll_to_top("titles scroll");
        }
        p.page = to;
        self.end_row();
        self.o.titles_page = p;
        let columns = [
            Column("Held", if known { 42.0 } else { 1.0 }),
            Column("Title", 0.0),
            Column("Where", 0.0),
            Column("Level", 54.0),
        ];
        let rest = self.rest();
        self.scrolled("titles scroll", rest);
        let at = self.columns(&columns);
        self.table_head(
            if known { &columns } else { &columns[1..] },
            if known { &at } else { &at[1..] },
        );
        for (i, x) in rows.iter().enumerate().skip(to * PAGE).take(PAGE) {
            let Some((y, click)) = self.table_row(&format!("title {}", x.number), i, false) else {
                continue;
            };
            let held = holds(x);
            if known {
                self.done_cell(&at[0], y, held);
            }
            self.cell(&at[1], y, t.text, &x.name);
            self.cell(&at[2], y, t.dim, x.group());
            if x.level > 0 {
                self.cell(&at[3], y, t.text, &x.level.to_string());
            }
            self.row_tip(y, &x.name, &[&x.hint]);
            if click {
                let status = match (known, held) {
                    (false, _) => "",
                    (_, true) => "held",
                    _ => "not held",
                };
                self.o.print_entry(&x.name, "", status, &x.hint, &x.url);
            }
        }
        if rows.is_empty() {
            self.line(t.dim, "No titles match.");
        }
        self.close();
    }

    pub fn cantrips(&mut self) {
        let t = self.t();
        let mut p = std::mem::take(&mut self.o.cantrips_page);
        if let Some(table) = &self.g.spell_table {
            if p.spells != table.spells.len() {
                p.spells = table.spells.len();
                p.all = cantrips::build(table.spells.iter().map(|(id, s)| (*id, s.name.as_str())));
            }
        }
        self.para(t.text, "The cantrip that raises each attribute, vital and skill, and the levels it comes in. Click a row to print its cantrips in chat.");
        self.entry(
            "cantrip search",
            CANTRIP_SEARCH,
            180.0,
            &mut p.search,
            Entry::filter("Search"),
            "Words to find: a skill, an attribute or a cantrip's name.",
        );
        self.end_row();
        let words = terms(&p.search);
        let rest = self.rest();
        self.scrolled("cantrips scroll", rest);
        if p.all.is_empty() {
            self.line(
                t.dim,
                "The spell table isn't loaded, so there is nothing to list.",
            );
        }
        let at = self.columns(&[Column("", 0.0), Column("", 0.0), Column("", 0.0)]);
        let mut group = "";
        let mut shown = 0;
        for r in p.all.iter().filter(|r| cantrips::matches(r, &words)) {
            if r.group != group {
                group = r.group;
                self.section(group);
            }
            shown += 1;
            let Some((y, click)) = self.table_row(&format!("cantrip {}", r.stat), shown, false)
            else {
                continue;
            };
            self.cell(&at[0], y, t.text, r.stat);
            self.cell(&at[1], y, t.text, r.cantrip);
            self.cell(&at[2], y, t.dim, &r.level_list());
            if click {
                self.o.print(&r.line());
            }
        }
        if shown == 0 && !p.all.is_empty() {
            self.line(t.dim, "No cantrips match.");
        }
        self.close();
        self.o.cantrips_page = p;
    }
}
