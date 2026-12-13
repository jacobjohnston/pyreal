//! The Character window's Titles tab: the titles the character holds, searched as the player
//! types and sorted by name or by when each came, the one shown marked, and a button that shows
//! the one chosen. A world may turn the tab off (`titles`); the Profile tab's list then stays.
//!
//! When each title came is kept per world and character in a small text file in the settings
//! folder ([`file_name`]). Titles already held when the file is first made have no date and sort
//! last under Newest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyreal_client_contract::UiRequest;

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The world policy's key for the tab.
pub const FEATURE: &str = "titles";

/// The search box's keyboard id.
const SEARCH_FIELD: u32 = 1200;

/// The Character window's tab index for the titles.
pub const TAB: usize = 3;

/// How the list is sorted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TitleSort {
    #[default]
    Name,
    /// The latest to come first; those with no date last, by name.
    Newest,
}

/// When each title came, on the wall clock, for one character; `0` for one held before the file.
#[derive(Debug, Default)]
pub struct TitleDates {
    dates: BTreeMap<u32, u64>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    /// The file was there when the character's titles were read.
    had_file: bool,
}

/// The file, in the settings folder, a character's title dates are kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-titles-{}-{}.txt", safe(address), safe(name))
}

/// The dates a file holds, `id wall` a line; a line it cannot read is passed over.
fn parse(text: &str) -> BTreeMap<u32, u64> {
    text.lines()
        .filter_map(|l| {
            let (id, at) = l.split_once('\t')?;
            Some((id.trim().parse().ok()?, at.trim().parse().ok()?))
        })
        .collect()
}

impl TitleDates {
    /// Read the dates kept for character `name` on the world at `address` in `dir`, once per
    /// character. With no folder, dates last only while the client runs.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
        self.had_file = text.is_some();
        self.dates = text.as_deref().map(parse).unwrap_or_default();
        self.loaded_for = Some(key);
    }

    /// Note the titles held at `wall`: one not seen before came now, unless this is the first
    /// list since the file was made, whose titles were held already.
    pub fn follow(&mut self, titles: &[(u32, String)], wall: u64) {
        if titles.is_empty() {
            return;
        }
        let at = if self.had_file { wall } else { 0 };
        let mut changed = false;
        for (id, _) in titles {
            if !self.dates.contains_key(id) {
                self.dates.insert(*id, at);
                changed = true;
            }
        }
        if !self.had_file {
            self.had_file = true;
            changed = true;
        }
        if changed {
            self.save();
        }
    }

    /// When title `id` came, if Pyreal saw it come.
    #[must_use]
    pub fn came(&self, id: u32) -> Option<u64> {
        self.dates.get(&id).copied().filter(|&at| at > 0)
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let text: String = self
            .dates
            .iter()
            .map(|(id, at)| format!("{id}\t{at}\n"))
            .collect();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the title dates were not kept: {e}");
        }
    }
}

/// The titles the list shows, in its order: those whose name holds `search`, sorted by `sort`.
#[must_use]
pub fn title_rows<'a>(
    titles: &'a [(u32, String)],
    search: &str,
    sort: TitleSort,
    dates: &TitleDates,
) -> Vec<&'a (u32, String)> {
    let search = search.trim().to_lowercase();
    let mut rows: Vec<_> = titles
        .iter()
        .filter(|(_, n)| search.is_empty() || n.to_lowercase().contains(&search))
        .collect();
    rows.sort_by(|a, b| {
        let by_name = a.1.to_lowercase().cmp(&b.1.to_lowercase());
        match sort {
            TitleSort::Name => by_name,
            TitleSort::Newest => dates.came(b.0).cmp(&dates.came(a.0)).then(by_name),
        }
    });
    rows
}

/// Where the Shown tag stands in row `r`: `w` wide, ending `pad` in from the row's right edge.
fn shown_tag(r: Rect, w: f32, pad: f32) -> Rect {
    Rect::new(r.right() - pad - w, r.y, w, r.h)
}

/// Show This Title, `w` wide at the window's button height, ending at `right` and centred
/// between the footer's `rule` and the frame's inside `foot`.
fn footer_button(rule: f32, foot: f32, right: f32, w: f32, k: f32) -> Rect {
    let h = 24.0 * k;
    Rect::new(right - w, rule + ((foot - rule - h) / 2.0).max(0.0), w, h)
}

impl Windows {
    /// Whether the Character window has its Titles tab: the world allows it, the era has
    /// titles, and the character holds some.
    pub(super) fn titles_tab_shown(&self, state: &GameState) -> bool {
        state.allows_feature(FEATURE)
            && !self.refuses(pyreal_client_contract::era::EraSurface::Titles)
            && !state.titles.titles.is_empty()
    }

    /// The Titles tab: the one shown, the search and sorts, the list, and Show This Title.
    pub(super) fn titles_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let value = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let gold = TextStyle::new(Family::Body, 12.0, 0xFFFF_CF6A).edge(ctx.colours.edge());
        let titles = &state.titles;
        let name_of = |id: u32| {
            titles
                .titles
                .iter()
                .find(|(t, _)| *t == id)
                .map(|(_, n)| n.as_str())
        };
        // Clear of the panel's corners, as the Skills tab's footer is.
        let (il, _, ir, _) = kit::panel_inset(p);
        let x = area.x + il.max(20.0 * k);
        let right = area.right() - ir.max(20.0 * k);
        let mut y = area.y;
        super::stats::label_and_value(
            p,
            Rect::new(area.x, y, area.w, 20.0 * k),
            &label,
            x,
            "Shown over your head",
            &value,
            right,
            name_of(titles.display).unwrap_or("None"),
        );
        y += 26.0 * k;
        // The sorts, then the search in the room left.
        let sorts = [("A to Z", TitleSort::Name), ("Newest", TitleSort::Newest)];
        let mut cx = right;
        for (caption, sort) in sorts.iter().rev() {
            let w = kit::button_label_width(p, caption) + 24.0 * k;
            cx -= w;
            let r = Rect::new(cx, y, w, 24.0 * k);
            let on = self.title_sort == *sort;
            if kit::button_lit(p, ctx, r, caption, true, on) && !on {
                self.title_sort = *sort;
                self.titles_scroll = 0.0;
            }
            cx -= 4.0 * k;
        }
        let search = Rect::new(x, y, cx - x - 4.0 * k, 24.0 * k);
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.title_search,
            &mut self.typing_field,
            SEARCH_FIELD,
            "Search titles",
        );
        y += 30.0 * k;
        let rows = title_rows(
            &titles.titles,
            &self.title_search,
            self.title_sort,
            &self.title_dates,
        );
        let count = if self.title_search.trim().is_empty() {
            match titles.titles.len() {
                1 => "You hold 1 title.".to_owned(),
                n => format!("You hold {n} titles."),
            }
        } else {
            format!("{} of {} titles match.", rows.len(), titles.titles.len())
        };
        p.text_in(
            &label,
            Rect::new(x, y, right - x, 18.0 * k),
            Align::Left,
            &count,
        );
        y += 24.0 * k;
        // The footer's rule stands where the Skills tab's does, inside the frame's foot.
        let rule = super::stats::footer_top(p, area);
        // The list, down to the footer; its rows' text lines up with the header's.
        let pad = 10.0 * k;
        let list = Rect::new(
            x - pad,
            y,
            right - x + 2.0 * pad,
            (rule - 4.0 * k - y).max(0.0),
        );
        let row_h = 22.0 * k;
        let scroll =
            kit::ScrollList::begin(p, ctx, list, rows.len(), row_h, &mut self.titles_scroll);
        {
            let input = &mut *ctx.input;
            input.nav.list_of_rows(list, &input.occluders);
        }
        let shown_w = p.measure(&gold, "Shown");
        for (i, (id, name)) in rows.iter().enumerate() {
            let Some(r) = scroll.row(i, row_h) else {
                continue;
            };
            let chosen = self.title_chosen == Some(*id);
            if chosen || ctx.input.hover(&r) {
                kit::list_highlight(p, r, chosen);
            }
            p.text_in(&value, r.offset(pad, 0.0), Align::Left, name);
            if *id == titles.display {
                p.text_in(&gold, shown_tag(r, shown_w, pad), Align::Right, "Shown");
            }
            if ctx.over(&r) && ctx.input.double_clicked(&r) {
                self.title_chosen = Some(*id);
                if *id != titles.display {
                    out.requests
                        .push(UiRequest::SetDisplayCharacterTitle { title_id: *id });
                }
            } else if ctx.over(&r) && ctx.input.clicked(&r) {
                self.title_chosen = Some(*id);
            }
        }
        scroll.end(p, ctx);
        // The footer: the one chosen, and the button that shows it.
        p.fill(Rect::new(list.x, rule, list.w, 1.0 * k), 0x60C8_B27A);
        let chosen = self.title_chosen.and_then(name_of);
        let caption = "Show This Title";
        let bw = kit::button_label_width(p, caption) + 24.0 * k;
        let button = footer_button(rule, super::stats::frame_foot(p, area), right, bw, k);
        if let Some(name) = chosen {
            p.text_in(
                &label,
                Rect::new(x, button.y, button.x - x - 8.0 * k, button.h),
                Align::Left,
                name,
            );
        }
        let can = self
            .title_chosen
            .is_some_and(|id| id != titles.display && chosen.is_some());
        if kit::button(p, ctx, button, caption, can) {
            if let Some(id) = self.title_chosen {
                out.requests
                    .push(UiRequest::SetDisplayCharacterTitle { title_id: id });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held() -> Vec<(u32, String)> {
        [(3, "Swordsman"), (1, "adventurer"), (2, "Drudge Slayer")]
            .iter()
            .map(|(i, n)| (*i, (*n).to_owned()))
            .collect()
    }

    #[test]
    fn titles_sort_by_name_ignoring_case_and_narrow_to_the_search() {
        let t = held();
        let d = TitleDates::default();
        let names =
            |rows: Vec<&(u32, String)>| rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(title_rows(&t, "", TitleSort::Name, &d)),
            ["adventurer", "Drudge Slayer", "Swordsman"]
        );
        assert_eq!(
            names(title_rows(&t, " SLAY", TitleSort::Name, &d)),
            ["Drudge Slayer"]
        );
    }

    #[test]
    fn titles_held_before_the_file_have_no_date_and_new_ones_sort_first() {
        let dir = std::env::temp_dir().join(format!("pyreal-titles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut d = TitleDates::default();
        d.load_for(Some(&dir), "127.0.0.1:9000", "Ardent");
        let mut t = held();
        d.follow(&t, 1_000);
        assert_eq!(d.came(1), None, "held before the file");
        t.push((9, "Bane of the Olthoi".into()));
        d.follow(&t, 2_000);
        assert_eq!(d.came(9), Some(2_000));
        let first = title_rows(&t, "", TitleSort::Newest, &d)[0].0;
        assert_eq!(first, 9);
        // Read again, the dates are kept and a title earned elsewhere is dated when seen.
        let mut again = TitleDates::default();
        again.load_for(Some(&dir), "127.0.0.1:9000", "Ardent");
        assert_eq!(again.came(9), Some(2_000));
        t.push((12, "Explorer".into()));
        again.follow(&t, 3_000);
        assert_eq!(again.came(12), Some(3_000));
        assert_eq!(again.came(3), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
