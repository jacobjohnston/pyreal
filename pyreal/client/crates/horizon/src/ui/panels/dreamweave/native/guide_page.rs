//! The Abilities page's Guide: every class ability by class, what it does by rank, and what the
//! character's affinity skill (or an example one) adds, from [`guide`].

use super::super::guide::{self, Affinity};
use super::super::links::wrap;
use super::super::DreamWeave;
use super::{scroll_room, Page, Styles, GREEN};
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The guide's search box and example skill box.
pub const SEARCH_FIELD: u32 = 0x0D57_0003;
pub const SKILL_FIELD: u32 = 0x0D57_0004;

/// The Abilities page's filter that shows the guide.
pub const GUIDE_FILTER: usize = 6;

/// A skill that adds nothing, in the standing lines.
const WARN: u32 = 0xFFFF_BF4D;

/// What the guide's list shows on a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// An ability, by its place in [`guide::all`].
    Ability(usize),
    /// The generated passive abilities.
    Passives,
}

/// A row of the list: a class's heading, or an entry.
#[derive(Debug, Clone, Copy)]
enum Line {
    Class(guide::Class),
    Entry(Entry),
}

/// The list's rows for `search`.
fn lines(search: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for c in guide::CLASSES {
        let mut head = false;
        for (i, a) in guide::all().iter().enumerate() {
            if a.class != c || !a.matches(search) {
                continue;
            }
            if !head {
                out.push(Line::Class(c));
                head = true;
            }
            out.push(Line::Entry(Entry::Ability(i)));
        }
    }
    if search.trim().is_empty() {
        out.push(Line::Entry(Entry::Passives));
    }
    out
}

/// The skill's standing for the character, or the example, and the line that says it.
#[must_use]
pub fn standing(
    skill: &str,
    state: &GameState,
    example: Option<(u32, bool)>,
) -> (Affinity, String) {
    if let Some((v, spec)) = example {
        let a = Affinity::new(f64::from(v), spec);
        let line = if v > 0 {
            format!(
                "{skill} {v} {}: x{:.2} on this ability's own bonus.",
                if spec { "Specialized" } else { "Trained" },
                a.m()
            )
        } else {
            format!("{skill} 0: no bonus.")
        };
        return (a, line);
    }
    if state.skills.is_empty() {
        return (
            Affinity::NONE,
            format!("{skill}: your skills aren't read yet."),
        );
    }
    let want = guide::key(skill);
    let Some(s) = state.skills.iter().find(|s| guide::key(&s.name) == want) else {
        return (
            Affinity::NONE,
            format!("{skill}: not found in your skills."),
        );
    };
    let a = Affinity::of(i64::from(s.value), s.training == 2, s.training == 3);
    let line = if a.skill > 0.0 {
        format!(
            "Your {skill}: {} {}: x{:.2} on this ability's own bonus.",
            s.value,
            if a.specialized {
                "Specialized"
            } else {
                "Trained"
            },
            a.m()
        )
    } else {
        format!(
            "Your {skill} is {}: no bonus (train it to scale this ability).",
            if s.training <= 1 {
                "untrained"
            } else {
                "not usable"
            }
        )
    };
    (a, line)
}

impl DreamWeave {
    /// Show `entry` in the guide, its row scrolled into the list's view.
    pub fn show_in_guide(&mut self, entry: Entry, scale: f32) {
        self.ability_filter = GUIDE_FILTER;
        self.guide_search.clear();
        self.guide_chosen = Some(entry);
        self.guide_detail_scroll = 0.0;
        let row = lines("")
            .iter()
            .position(|l| matches!(l, Line::Entry(e) if *e == entry))
            .unwrap_or(0);
        #[allow(clippy::cast_precision_loss)]
        {
            self.guide_scroll = (row as f32 * 22.0 * scale - 66.0 * scale).max(0.0);
        }
    }

    /// The example skill typed, and whether it is Specialized, while the example is chosen.
    fn example(&self) -> Option<(u32, bool)> {
        self.guide_example.then(|| {
            let v = self
                .guide_skill
                .trim()
                .parse::<u32>()
                .unwrap_or(0)
                .min(5000);
            (v, self.guide_specialized)
        })
    }

    /// The guide under the Abilities page's filters, in `r`.
    pub(super) fn guide_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = 236.0 * k;
        let search = Rect::new(r.x, r.y + 6.0 * k, lw, 24.0 * k);
        let before = self.guide_search.clone();
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.guide_search,
            pg.typing,
            SEARCH_FIELD,
            "Search the guide",
        );
        if self.guide_search != before {
            self.guide_scroll = 0.0;
        }
        let list = Rect::new(
            r.x,
            search.bottom() + 6.0 * k,
            lw,
            r.bottom() - search.bottom() - 6.0 * k,
        );
        self.guide_list(p, ctx, list, st);
        let x = list.right() + 14.0 * k;
        let w = r.right() - x;
        let strip = Rect::new(x, r.y + 6.0 * k, w, 24.0 * k);
        self.guide_whose(p, ctx, strip, pg, st);
        let area = Rect::new(
            x,
            strip.bottom() + 8.0 * k,
            w,
            r.bottom() - strip.bottom() - 8.0 * k,
        );
        self.guide_detail(p, ctx, area, pg.state, st, out);
    }

    fn guide_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, list: Rect, st: &Styles) {
        let k = p.scale;
        kit::well(p, list);
        let rows = lines(&self.guide_search);
        let row_h = 22.0 * k;
        let inner = Rect::new(
            list.x + 4.0 * k,
            list.y + 4.0 * k,
            list.w - 8.0 * k,
            list.h - 8.0 * k,
        );
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        let offset = kit::scroll(p, ctx, inner, content, &mut self.guide_scroll);
        let bar = scroll_room(p, inner, content);
        p.list.push_clip(inner);
        if rows.is_empty() {
            p.text(
                &st.dim,
                inner.x + 6.0 * k,
                inner.y + 4.0 * k,
                "No ability matches that.",
            );
        }
        for (n, line) in rows.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + row_h * n as f32;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let row = Rect::new(inner.x, y, inner.w - bar, row_h);
            let entry = match line {
                Line::Class(c) => {
                    p.text_in(
                        &st.card,
                        Rect::new(row.x + 4.0 * k, y, row.w, row_h),
                        Align::Left,
                        c.name(),
                    );
                    continue;
                }
                Line::Entry(e) => e,
            };
            if self.guide_chosen == Some(entry) {
                p.fill(row, 0x40C8_A862);
            } else if ctx.over(&row) && ctx.over(&inner) {
                p.fill(row, 0x20FF_FFFF);
            }
            if ctx.input.clicked(&row) && ctx.over(&inner) {
                self.guide_chosen = Some(entry);
                self.guide_detail_scroll = 0.0;
            }
            let (name, right) = match entry {
                Entry::Ability(i) => {
                    let a = &guide::all()[i];
                    (a.name.to_owned(), format!("Tier {}", a.tier))
                }
                Entry::Passives => ("Passive abilities".to_owned(), String::new()),
            };
            p.text_in(
                &st.text,
                Rect::new(row.x + 14.0 * k, y, row.w * 0.7, row_h),
                Align::Left,
                &name,
            );
            p.text_in(
                &st.dim,
                Rect::new(row.x, y, row.w - 6.0 * k, row_h),
                Align::Right,
                &right,
            );
        }
        p.list.pop_clip();
    }

    /// Whose skills the numbers are worked out from: the character's or an example.
    fn guide_whose(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
    ) {
        let k = p.scale;
        let names = ["My skills", "Example"];
        let radios = Rect::new(r.x, r.y, 200.0 * k, r.h);
        if let Some(i) = kit::radios(
            p,
            ctx,
            radios,
            &names,
            Some(usize::from(self.guide_example)),
        ) {
            self.guide_example = i == 1;
            if self.guide_example && self.guide_skill.trim().is_empty() {
                "200".clone_into(&mut self.guide_skill);
            }
        }
        if ctx.over_quiet(&radios) {
            self.tip = Some((
                "Whose skills".to_owned(),
                vec![
                    "My skills uses your skills as the Character window shows them, buffs included. Example uses the skill value you type for every ability."
                        .to_owned(),
                    guide::RULE.to_owned(),
                ],
            ));
        }
        if !self.guide_example {
            return;
        }
        let field = Rect::new(radios.right() + 6.0 * k, r.y, 64.0 * k, r.h);
        kit::text_box_aligned(
            p,
            ctx,
            field,
            &mut self.guide_skill,
            pg.typing,
            SKILL_FIELD,
            Align::Right,
        );
        self.guide_skill.retain(|c| c.is_ascii_digit());
        self.guide_skill.truncate(4);
        if ctx.over_quiet(&field) {
            self.tip = Some((
                "Example skill".to_owned(),
                vec![
                    "The affinity skill's value for every ability on this page (its current, buffed value)."
                        .to_owned(),
                ],
            ));
        }
        let cb = Rect::new(field.right() + 10.0 * k, r.y, 18.0 * k, r.h);
        if let Some(on) = kit::checkbox(p, ctx, cb, self.guide_specialized) {
            self.guide_specialized = on;
        }
        let label = Rect::new(cb.right() + 4.0 * k, r.y, 100.0 * k, r.h);
        p.text_in(&st.text, label, Align::Left, "Specialized");
        if ctx.input.clicked(&label) {
            self.guide_specialized = !self.guide_specialized;
        }
    }

    /// The entry chosen, scrolled in `area`.
    fn guide_detail(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
        state: &GameState,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let content = self.guide_content_h;
        let offset = kit::scroll(p, ctx, area, content, &mut self.guide_detail_scroll);
        let bar = scroll_room(p, area, content);
        let w = area.w - bar - 6.0 * k;
        p.list.push_clip(area);
        let top = area.y - offset;
        let mut y = top;
        match self.guide_chosen {
            None => {
                y = self.para(p, ctx, &st.text, area.x, y, w, guide::RULE, out);
                y += 6.0 * k;
                p.text(
                    &st.dim,
                    area.x,
                    y,
                    "Choose an ability to see what it does by rank.",
                );
                y += 18.0 * k;
            }
            Some(Entry::Passives) => {
                p.text(&st.head, area.x, y, "Passive abilities");
                y += 24.0 * k;
                p.text(&st.dim, area.x, y, "Training, Enhanced stats and Ratings");
                y += 22.0 * k;
                for para in guide::PASSIVES {
                    y = self.para(p, ctx, &st.text, area.x, y, w, para, out) + 6.0 * k;
                }
            }
            Some(Entry::Ability(i)) => {
                y = self.guide_ability(p, ctx, area.x, y, w, i, state, st, out);
            }
        }
        y += 8.0 * k;
        y = self.para(p, ctx, &st.dim, area.x, y, w, guide::SOURCE, out);
        p.list.pop_clip();
        self.guide_content_h = y - top + 4.0 * k;
    }

    /// `text` wrapped to `w` from `x`, `y`; where the next line starts.
    #[allow(clippy::too_many_arguments)]
    fn para(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        style: &TextStyle,
        x: f32,
        y: f32,
        w: f32,
        text: &str,
        out: &mut Outcome,
    ) -> f32 {
        let lh = p.line_height(style).max(15.0 * p.scale);
        let n = self.linked_text(p, ctx, style, x, y, w, lh, text, out);
        #[allow(clippy::cast_precision_loss)]
        {
            y + lh * n as f32
        }
    }

    /// One ability: its heading, what it does, the skills it reads, its numbers by rank and its
    /// notes. Where the next line starts.
    #[allow(clippy::too_many_arguments)]
    fn guide_ability(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        mut y: f32,
        w: f32,
        i: usize,
        state: &GameState,
        st: &Styles,
        out: &mut Outcome,
    ) -> f32 {
        let k = p.scale;
        let a = &guide::all()[i];
        p.text(&st.head, x, y, a.name);
        y += 24.0 * k;
        let ranks = if a.max_rank == 1 { "rank" } else { "ranks" };
        let meta = format!(
            "{}  ·  {}  ·  {} {ranks}, {}",
            a.class.name(),
            guide::tier_text(a.tier),
            a.max_rank,
            a.cost_text()
        );
        y = self.para(p, ctx, &st.dim, x, y, w, &meta, out) + 4.0 * k;
        y = self.para(p, ctx, &st.text, x, y, w, a.summary, out) + 6.0 * k;
        // One standing per skill the ability reads.
        let example = self.example();
        let mut standings = Vec::new();
        for skill in a.skills() {
            let (aff, line) = standing(skill, state, example);
            let colour = if aff.skill > 0.0 { GREEN } else { WARN };
            y = self.para(p, ctx, &st.dim.colour(colour), x, y, w, &line, out);
            standings.push((skill, aff));
        }
        if a.skill.is_none() {
            y = self.para(
                p,
                ctx,
                &st.dim,
                x,
                y,
                w,
                "No skill changes this ability.",
                out,
            );
        }
        y += 8.0 * k;
        y = guide_table(p, x, y, w, a, &standings, st);
        y += 8.0 * k;
        for note in a.notes {
            y = self.para(p, ctx, &st.dim, x, y, w, &format!("- {note}"), out) + 2.0 * k;
        }
        y
    }
}

/// The ability's rows, a column a rank: the value, and where the skill changes it, what it is
/// with the skill. Where the next line starts.
fn guide_table(
    p: &mut Painter<'_>,
    x: f32,
    mut y: f32,
    w: f32,
    a: &guide::Ability,
    standings: &[(&str, Affinity)],
    st: &Styles,
) -> f32 {
    let k = p.scale;
    let lh = 16.0 * k;
    let label_w = (w * 0.42).max(120.0 * k);
    #[allow(clippy::cast_precision_loss)]
    let col_w = (w - label_w) / a.max_rank as f32;
    let col_x = |r: u32| {
        #[allow(clippy::cast_precision_loss)]
        {
            x + label_w + col_w * (r - 1) as f32
        }
    };
    let head = st.dim.colour(super::GOLD);
    for r in 1..=a.max_rank {
        p.text_in(
            &head,
            Rect::new(col_x(r) + 4.0 * k, y, col_w - 8.0 * k, lh),
            Align::Left,
            &format!("Rank {r}"),
        );
    }
    y += lh + 4.0 * k;
    p.fill(Rect::new(x, y - 2.0 * k, w, k.max(1.0)), 0x608A_6A3A);
    for (n, row) in a.rows.iter().enumerate() {
        let aff = if row.scales {
            let skill = row.skill.or(a.skill).unwrap_or("");
            standings
                .iter()
                .find(|(s, _)| s.eq_ignore_ascii_case(skill))
                .map_or(Affinity::NONE, |(_, a)| *a)
        } else {
            Affinity::NONE
        };
        let label = wrap(p, &st.dim, row.label, label_w - 10.0 * k);
        let cells: Vec<(String, Option<String>)> = (1..=a.max_rank)
            .map(|r| {
                let (base, with) = (row.base(r), row.at(r, aff));
                let changed = row.scales && aff.skill > 0.0 && (with - base).abs() >= 0.005;
                (
                    row.text(base),
                    changed.then(|| format!("-> {}", row.text(with))),
                )
            })
            .collect();
        let tall = cells.iter().any(|c| c.1.is_some());
        let lines = label.len().max(if tall { 2 } else { 1 });
        #[allow(clippy::cast_precision_loss)]
        let h = lh * lines as f32 + 6.0 * k;
        if n % 2 == 0 {
            p.fill(Rect::new(x, y, w, h), 0x18FF_FFFF);
        }
        for (j, l) in label.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            p.text(&st.dim, x + 4.0 * k, y + 3.0 * k + lh * j as f32, l);
        }
        for (r, (base, with)) in (1..=a.max_rank).zip(cells) {
            let cx = col_x(r) + 4.0 * k;
            p.text(&st.text, cx, y + 3.0 * k, &base);
            if let Some(with) = with {
                p.text(&st.text.colour(GREEN), cx, y + 3.0 * k + lh, &with);
            }
        }
        y += h;
    }
    y
}
