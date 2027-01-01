//! The Journal's Spawns tab: the observed creatures on the left, searched and sorted, those on
//! the radar marked and first; on the right one creature's Information (kills, a loot summary,
//! where it was seen, and the damage both ways by type) or its Loot Drops (every item found on its
//! corpses, the chance of each, pyreals a corpse and the last corpse), each behind an icon tab. Its
//! Items list holds the things found lying in the world, and either page puts its spawn regions on
//! the map.

use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::hud::{glyphs, grouped};
use crate::ui::kit::{self, Ctx};
use crate::ui::monsters::{Monster, Place, Tally};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::spawns::{Area, Full, Thing};

/// The button that puts a monster's or thing's spawn regions on the map, and takes them off.
pub const SHOW_REGIONS: &str = "Show Spawn Regions";
pub const HIDE_REGIONS: &str = "Hide Spawn Regions";
/// What a pick past the map's five is told.
pub const REFUSED: &str = "The map shows five already. Clear one from its list first.";
/// How long, in seconds, that is shown.
const REFUSED_SECONDS: f64 = 6.0;
/// The list's two halves.
pub const CREATURES: &str = "Creatures";
pub const ITEMS: &str = "Items";
/// The icon tabs' tooltips, and their labels among the page's buttons.
pub const INFORMATION: &str = "Information";
pub const LOOT_DROPS: &str = "Loot Drops";

/// The search box's keyboard id.
const SEARCH_FIELD: u32 = 1210;

/// The green of a monster on the radar now.
const NEARBY: u32 = 0xFF7C_E07C;

/// How the list is sorted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    /// Last seen first.
    #[default]
    Recent,
    Kills,
    Name,
}

/// The tab's own state.
#[derive(Debug, Default)]
pub struct View {
    search: String,
    sort: Sort,
    chosen: Option<String>,
    loot: bool,
    /// The list shows the things on the ground, and the one chosen there.
    ground: bool,
    chosen_thing: Option<String>,
    /// Until when the map's refusal of a sixth pick is shown.
    refused: Option<f64>,
    /// The page's buttons drawn this frame, by label.
    buttons: Vec<(&'static str, Rect)>,
    list_scroll: f32,
    loot_scroll: f32,
    /// The chosen creature's Information, and where the chosen thing was found.
    pane: super::reading_pane::ReadingPane,
    found_pane: super::reading_pane::ReadingPane,
    /// The chosen creature's weakness table row in a sentence, by its name in lower case.
    weakness: Option<(String, String)>,
    /// The row's sentence as last drawn on the Information page.
    weakness_drawn: Option<String>,
}

/// Seconds ago in words: just now, 4 minutes ago, 2 hours ago, 3 days ago.
#[must_use]
pub fn ago(seconds: u64) -> String {
    let plural = |n: u64, w: &str| format!("{n} {w}{} ago", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "just now".to_owned(),
        60..3_600 => plural(seconds / 60, "minute"),
        3_600..86_400 => plural(seconds / 3_600, "hour"),
        _ => plural(seconds / 86_400, "day"),
    }
}

/// A place in map coordinates as the journal writes it: 40.8N, 33.5E.
#[must_use]
pub fn coords(ns: f32, ew: f32) -> String {
    format!(
        "{:.1}{}, {:.1}{}",
        ns.abs(),
        if ns >= 0.0 { "N" } else { "S" },
        ew.abs(),
        if ew >= 0.0 { "E" } else { "W" }
    )
}

/// The monsters the list shows, in its order: those whose name holds `search`, the ones on the
/// radar first, then by `sort`.
#[must_use]
pub fn listed<'a>(
    all: impl Iterator<Item = &'a Monster>,
    nearby: &dyn Fn(&Monster) -> bool,
    search: &str,
    sort: Sort,
) -> Vec<&'a Monster> {
    let search = search.trim().to_lowercase();
    let mut out: Vec<&Monster> = all
        .filter(|m| search.is_empty() || m.name.to_lowercase().contains(&search))
        .collect();
    out.sort_by(|a, b| {
        nearby(b)
            .cmp(&nearby(a))
            .then_with(|| match sort {
                Sort::Recent => b.last_seen.cmp(&a.last_seen),
                Sort::Kills => b.kills.cmp(&a.kills),
                Sort::Name => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// The sentence under a table of hits: how often blows were evaded and spells resisted.
fn misses(evaded: Option<u32>, resisted: u32, yours: bool) -> Option<String> {
    let (who, whose) = if yours {
        ("It", "your")
    } else {
        ("You", "its")
    };
    let resist = match resisted {
        0 => None,
        1 => Some(format!("resisted {whose} spells once")),
        n => Some(format!("resisted {whose} spells {n} times")),
    };
    match (evaded, resist) {
        (Some(e), Some(r)) => Some(format!("{who} evaded {e}% of {whose} blows and {r}.")),
        (Some(e), None) => Some(format!("{who} evaded {e}% of {whose} blows.")),
        (None, Some(r)) => Some(format!("{who} {r}.")),
        (None, None) => None,
    }
}

impl Windows {
    /// Show the chosen creature's Loot Drops, or its Information.
    pub fn show_monster_loot(&mut self, loot: bool) {
        self.monsters_view.loot = loot;
    }

    /// Whether the chosen creature's Loot Drops are shown, not its Information.
    #[must_use]
    pub fn monster_loot_shown(&self) -> bool {
        self.monsters_view.loot
    }

    /// The Spawns tab's page buttons and icon tabs drawn this frame, by label.
    #[must_use]
    pub fn monster_buttons(&self) -> &[(&'static str, Rect)] {
        &self.monsters_view.buttons
    }

    /// Whether the refusal of a sixth pick is on the Spawns tab now.
    #[must_use]
    pub fn monster_pick_refused(&self) -> bool {
        self.monsters_view.refused.is_some()
    }

    /// Show the creatures on the tab's list, or the items on the ground.
    pub fn show_ground_items(&mut self, ground: bool) {
        self.monsters_view.ground = ground;
    }

    /// The creature chosen on the Spawns tab, for its weakness table row.
    #[must_use]
    pub fn chosen_monster(&self) -> Option<&str> {
        (!self.monsters_view.ground)
            .then_some(self.monsters_view.chosen.as_deref())
            .flatten()
    }

    /// The weakness table's row the Information page drew last frame.
    #[must_use]
    pub fn monster_weakness_drawn(&self) -> Option<&str> {
        self.monsters_view.weakness_drawn.as_deref()
    }

    /// The weakness table's row for the creatures named `name`, in a sentence; `None` when no
    /// table has it.
    pub fn set_monster_weakness(&mut self, name: &str, words: Option<String>) {
        self.monsters_view.weakness = words.map(|w| (name.to_lowercase(), w));
    }

    /// Choose the monster, or with [`Self::show_ground_items`] the thing, named `name`.
    pub fn choose_monster(&mut self, name: &str) {
        if self.monsters_view.ground {
            self.monsters_view.chosen_thing = Some(name.to_owned());
        } else {
            self.monsters_view.chosen = Some(name.to_owned());
        }
    }

    /// Where Show Spawn Regions stands on a page `pane`: at the right of the line under the name.
    fn regions_button_rect(p: &Painter<'_>, pane: Rect) -> Rect {
        let k = p.scale;
        let w = kit::button_label_width(p, HIDE_REGIONS)
            .max(kit::button_label_width(p, SHOW_REGIONS))
            + 24.0 * k;
        Rect::new(pane.right() - 14.0 * k - w, pane.y + 38.0 * k, w, 24.0 * k)
    }

    /// Show Spawn Regions, which opens the map on the area `most` seen, or Hide Spawn Regions once
    /// the map shows them; a sixth pick is refused and told so.
    fn spawn_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        name: &str,
        thing: bool,
        most: Option<(f32, f32)>,
    ) {
        let picks = &mut self.monsters.picks;
        let shown = picks.shown(name, thing);
        let label = if shown { HIDE_REGIONS } else { SHOW_REGIONS };
        self.monsters_view.buttons.push((label, r));
        if !kit::button(p, ctx, r, label, shown || most.is_some()) {
            return;
        }
        if shown {
            picks.remove(name, thing);
        } else if picks.add(name, thing) == Err(Full) {
            self.monsters_view.refused = Some(ctx.time + REFUSED_SECONDS);
        } else if let Some((ns, ew)) = most {
            self.show_place_on_map(
                (f64::from(ns), f64::from(ew)),
                Some(name.to_owned()),
                ctx.time,
            );
        }
    }

    /// The pane's foot, taller while the refusal of a sixth pick is shown above its buttons, until
    /// the map has room again.
    fn pane_foot(&mut self, p: &mut Painter<'_>, ctx: &Ctx<'_>, pane: Rect) -> Rect {
        let k = p.scale;
        let refused = self
            .monsters_view
            .refused
            .is_some_and(|until| ctx.time < until)
            && self.monsters.picks.list.len() >= crate::ui::spawns::PICKS_MOST;
        if !refused {
            self.monsters_view.refused = None;
            return Rect::new(pane.x, pane.bottom() - 40.0 * k, pane.w, 40.0 * k);
        }
        let foot = Rect::new(pane.x, pane.bottom() - 60.0 * k, pane.w, 60.0 * k);
        let style = TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
        let line = Rect::new(
            foot.x + 12.0 * k,
            foot.y + 2.0 * k,
            foot.w - 24.0 * k,
            18.0 * k,
        );
        p.text_in(&style, line, Align::Right, &p.fit(&style, REFUSED, line.w));
        foot
    }

    /// The tabs at the list's top between the creatures and the items on the ground; what is left
    /// of the list under them.
    fn list_switch(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, list: Rect) -> Rect {
        let k = p.scale;
        let strip = Rect::new(
            list.x + 6.0 * k,
            list.y + 6.0 * k,
            list.w - 8.0 * k,
            26.0 * k,
        );
        let mut at = usize::from(self.monsters_view.ground);
        if kit::inner_tabs_on(p, ctx, strip, list, &[CREATURES, ITEMS], &mut at) {
            self.monsters_view.ground = at == 1;
            self.monsters_view.list_scroll = 0.0;
        }
        Rect::new(list.x, list.y + 32.0 * k, list.w, list.h - 32.0 * k)
    }

    /// The sort buttons in a row from `(x, y)`, the one `lit` lit as the chosen of several.
    fn sort_buttons(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        x: f32,
        y: f32,
        sorts: &[(&'static str, Sort)],
        lit: impl Fn(Sort) -> bool,
    ) {
        let k = p.scale;
        let mut cx = x;
        for &(caption, sort) in sorts {
            let w = kit::button_label_width(p, caption) + 24.0 * k;
            let r = Rect::new(cx, y, w, 24.0 * k);
            self.monsters_view.buttons.push((caption, r));
            let on = lit(sort);
            if kit::button_lit(p, ctx, r, caption, true, on) && !on {
                self.monsters_view.sort = sort;
                self.monsters_view.list_scroll = 0.0;
            }
            cx += w + 4.0 * k;
        }
    }

    /// The Information and Loot Drops icon tabs at the right of the page's head; where they start.
    fn page_tabs(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, pane: Rect) -> f32 {
        let k = p.scale;
        let (w, h, side) = (44.0 * k, 26.0 * k, 18.0 * k);
        let x0 = pane.right() - 14.0 * k - 2.0 * w + 4.0 * k;
        let pages = [
            (INFORMATION, glyphs::INFO, false),
            (LOOT_DROPS, glyphs::TREASURE_CHEST, true),
        ];
        for (i, (tip, glyph, loot)) in pages.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: two tabs.
            let r = Rect::new(x0 + i as f32 * (w - 4.0 * k), pane.y + 10.0 * k, w, h);
            let on = self.monsters_view.loot == loot;
            let over = ctx.over(&r);
            let colour = kit::tab_face(p, r, on, over);
            let mark = Rect::new(
                r.x + (r.w - side) / 2.0,
                r.y + (r.h - side) / 2.0,
                side,
                side,
            );
            glyphs::draw_edged(
                p,
                glyph,
                mark,
                colour,
                0xFF00_0000,
                k.round().max(1.0),
                true,
            );
            self.monsters_view.buttons.push((tip, r));
            if over {
                self.tip = Some((tip.to_owned(), Vec::new()));
                if ctx.input.clicked(&r) && !on {
                    self.monsters_view.loot = loot;
                    self.monsters_view.loot_scroll = 0.0;
                }
            }
        }
        x0
    }

    /// The Spawns tab.
    pub(super) fn journal_monsters(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let k = p.scale;
        self.monsters_view.buttons.clear();
        self.monsters_view.weakness_drawn = None;
        let list_w = (0.31 * body.w).round().max(256.0 * k);
        let list = Rect::new(body.x, body.y, list_w, body.h);
        p.fill(list, 0x6010_0C08);
        let rest = self.list_switch(p, ctx, list);
        let pane = Rect::new(
            list.right() + 12.0 * k,
            body.y,
            body.right() - list.right() - 12.0 * k,
            body.h,
        );
        if self.monsters_view.ground {
            self.thing_list(p, ctx, state, rest);
            kit::panel(p, pane, 0.5);
            self.thing_page(p, ctx, state, pane);
            return;
        }
        self.monster_list(p, ctx, state, rest);
        kit::panel(p, pane, 0.5);
        let chosen = self
            .monsters_view
            .chosen
            .as_ref()
            .and_then(|n| self.monsters.by_name.get(&n.to_lowercase()))
            .cloned();
        let Some(m) = chosen else {
            let dim =
                TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
            let words = if self.monsters.by_name.is_empty() {
                "Creatures you meet are listed here when they come within range of your radar."
            } else {
                "Choose a creature to see what you know of it."
            };
            p.text_in(&dim, pane, Align::Centre, words);
            return;
        };
        let nearby = self
            .monsters
            .nearby
            .values()
            .any(|n| n.eq_ignore_ascii_case(&m.name));
        let y = self.monster_head(p, ctx, state, pane, &m, nearby);
        let foot = self.pane_foot(p, ctx, pane);
        let area = Rect::new(pane.x + 14.0 * k, y, pane.w - 28.0 * k, foot.y - y);
        if self.monsters_view.loot {
            self.monster_loot(p, ctx, state, area, &m);
        } else {
            self.monster_summary(p, ctx, area, &m);
        }
        let rr = Self::regions_button_rect(p, pane);
        let most = m.regions.iter().max_by_key(|a| a.seen).map(Area::centre);
        self.spawn_button(p, ctx, rr, &m.name, false, most);
        // Show on Map and Forget This Creature.
        let forget = "Forget This Creature";
        let fw = kit::button_label_width(p, forget) + 24.0 * k;
        let fr = Rect::new(
            foot.right() - 12.0 * k - fw,
            foot.bottom() - 34.0 * k,
            fw,
            26.0 * k,
        );
        let show = "Show on Map";
        let sw = kit::button_label_width(p, show) + 24.0 * k;
        let sr = Rect::new(fr.x - 8.0 * k - sw, fr.y, sw, fr.h);
        let first = m.places.first().cloned();
        let shown = first.is_some() || !m.regions.is_empty();
        if kit::button(p, ctx, sr, show, shown) {
            if let Some(most) = m.regions.iter().max_by_key(|a| a.seen) {
                // Centred on the region it was seen in most.
                let (ns, ew) = most.centre();
                self.show_place_on_map(
                    (f64::from(ns), f64::from(ew)),
                    Some(m.name.clone()),
                    ctx.time,
                );
            } else if let Some(place) = first {
                self.show_monster_place(&m, &place, ctx.time);
            }
        }
        if kit::button(p, ctx, fr, forget, true) {
            self.monsters.forget(&m.name);
            self.monsters_view.chosen = None;
        }
    }

    fn show_monster_place(&mut self, m: &Monster, place: &Place, now: f64) {
        self.show_place_on_map(
            (f64::from(place.ns), f64::from(place.ew)),
            Some(m.name.clone()),
            now,
        );
    }

    /// The observed creatures: the search, the sorts, and a row each.
    fn monster_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        list: Rect,
    ) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let search = Rect::new(
            list.x + 6.0 * k,
            list.y + 6.0 * k,
            list.w - 12.0 * k,
            24.0 * k,
        );
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.monsters_view.search,
            &mut self.typing_field,
            SEARCH_FIELD,
            "Search creatures",
        );
        let cy = search.bottom() + 6.0 * k;
        let sorts = [
            ("Recent", Sort::Recent),
            ("Kills", Sort::Kills),
            ("Name", Sort::Name),
        ];
        let current = self.monsters_view.sort;
        self.sort_buttons(p, ctx, list.x + 6.0 * k, cy, &sorts, |s| s == current);
        let foot = 22.0 * k;
        let rows_r = Rect::new(
            list.x,
            cy + 30.0 * k,
            list.w,
            list.bottom() - cy - 30.0 * k - foot,
        );
        let near: Vec<String> = self
            .monsters
            .nearby
            .values()
            .map(|n| n.to_lowercase())
            .collect();
        let is_near = |m: &Monster| near.contains(&m.name.to_lowercase());
        let shown: Vec<Monster> = listed(
            self.monsters.by_name.values(),
            &is_near,
            &self.monsters_view.search,
            self.monsters_view.sort,
        )
        .into_iter()
        .cloned()
        .collect();
        if self.monsters_view.chosen.is_none() {
            self.monsters_view.chosen = shown.first().map(|m| m.name.clone());
        }
        let rows = kit::ScrollList::begin(
            p,
            ctx,
            rows_r,
            shown.len(),
            40.0 * k,
            &mut self.monsters_view.list_scroll,
        );
        for (i, m) in shown.iter().enumerate() {
            let Some(row) = rows.row(i, 38.0 * k) else {
                continue;
            };
            let on = self
                .monsters_view
                .chosen
                .as_ref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&m.name));
            if on || ctx.input.hover(&row) {
                kit::list_highlight(p, row, on);
            }
            let tx = row.x + 22.0 * k;
            if is_near(m) {
                let d = 7.0 * k;
                p.fill(Rect::new(row.x + 9.0 * k, row.y + 9.0 * k, d, d), NEARBY);
            }
            let room = row.right() - tx - 6.0 * k;
            p.text(&name, tx, row.y + 2.0 * k, &p.fit(&name, &m.name, room));
            let killed = match m.kills {
                0 => "Never killed".to_owned(),
                n => format!("{n} killed"),
            };
            let when = if is_near(m) {
                "just now".to_owned()
            } else {
                ago(state.wall.saturating_sub(m.last_seen))
            };
            // The shorter wording is used when the full one would run under the scrollbar.
            let long = format!("{killed}, seen {when}");
            let line = if p.measure(&dim, &long) <= room {
                long
            } else {
                p.fit(&dim, &format!("{killed}, {when}"), room)
            };
            p.text(&dim, tx, row.y + 20.0 * k, &line);
            if ctx.over(&row) && ctx.input.clicked(&row) && !on {
                self.monsters_view.chosen = Some(m.name.clone());
                self.monsters_view.loot_scroll = 0.0;
            }
        }
        rows.end(p, ctx);
        let count = match self.monsters.by_name.len() {
            1 => "1 creature observed".to_owned(),
            n => format!("{n} creatures observed"),
        };
        p.text_in(
            &dim,
            Rect::new(
                list.x + 10.0 * k,
                list.bottom() - foot,
                list.w - 20.0 * k,
                foot,
            ),
            Align::Left,
            &count,
        );
    }

    /// The creature's name, when it was seen, and the Information and Loot Drops tabs; where the
    /// rest starts.
    fn monster_head(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        pane: Rect,
        m: &Monster,
        nearby: bool,
    ) -> f32 {
        let k = p.scale;
        let big =
            TextStyle::new(Family::Heading, 24.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let x = pane.x + 14.0 * k;
        let cx = self.page_tabs(p, ctx, pane);
        p.text(
            &big,
            x,
            pane.y + 10.0 * k,
            &p.fit(&big, &m.name, cx - x - 8.0 * k),
        );
        let times = match m.seen {
            0 => "Not seen on the radar yet.".to_owned(),
            1 => "Seen once.".to_owned(),
            n => format!("Seen {n} times."),
        };
        let when = if nearby {
            "On your radar now.".to_owned()
        } else {
            format!("Last seen {}.", ago(state.wall.saturating_sub(m.last_seen)))
        };
        let room = Self::regions_button_rect(p, pane).x - 8.0 * k - x;
        let line = p.fit(&dim, &format!("{times} {when}"), room);
        p.text(&dim, x, pane.y + 42.0 * k, &line);
        pane.y + 66.0 * k
    }

    /// The Information: kills and a loot summary, the places, and the hits both ways.
    fn monster_summary(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, area: Rect, m: &Monster) {
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 16.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let text = TextStyle::new(Family::Body, 12.5, ctx.colours.text()).edge(ctx.colours.edge());
        let area = self.monsters_view.pane.begin(p, ctx, area, &m.name);
        let col = (area.w - 18.0 * k) / 2.0;
        let mut y = area.y;
        p.text(&section, area.x, y, "KILLS AND LOOT");
        p.text(&section, area.x + col + 18.0 * k, y, "WHERE SEEN");
        y += 22.0 * k;
        let row_h = 17.0 * k;
        let mut rows: Vec<(String, String)> = vec![("Killed".into(), m.kills.to_string())];
        if let Some(x) = m.xp_per_kill() {
            rows.push(("XP per kill".into(), grouped(x)));
        }
        if let Some(t) = m.time_to_kill() {
            rows.push(("Time to kill".into(), format!("{t:.1} seconds")));
        }
        rows.push(("Corpses opened".into(), m.corpses.to_string()));
        if m.corpses > 0 {
            let each = m.pyreals / u64::from(m.corpses);
            rows.push((
                "Pyreals".into(),
                format!("{} ({each} a corpse)", grouped(m.pyreals)),
            ));
            let items: u64 = m.loot.iter().map(|l| l.found).sum();
            let kinds = m.loot.len();
            rows.push((
                "Items found".into(),
                match kinds {
                    1 => format!("{items} of 1 kind"),
                    n => format!("{items} of {n} kinds"),
                },
            ));
            if let Some(l) = m.most_often() {
                let pct = l.corpses * 100 / m.corpses;
                rows.push(("Most often".into(), format!("{} ({pct}%)", l.name)));
            }
        }
        for (i, (l, v)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(area.x, y + i as f32 * row_h, col, row_h);
            p.text_in(&dim, r, Align::Left, l);
            let room = col - p.measure(&dim, l) - 10.0 * k;
            p.text_in(&text, r, Align::Right, &p.fit(&text, v, room));
        }
        // The places, each a link that opens the map there.
        let px = area.x + col + 18.0 * k;
        if m.places.is_empty() {
            p.text_in(
                &dim,
                Rect::new(px, y, col, row_h),
                Align::Left,
                "Nowhere yet.",
            );
        }
        let mut link = None;
        for (i, place) in m.places.iter().take(rows.len().max(4)).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(px, y + i as f32 * row_h, col, row_h);
            let at = coords(place.ns, place.ew);
            let left = if place.dungeon.is_some() {
                format!("Dungeon by {at}")
            } else {
                at
            };
            let times = match place.times {
                1 => "once".to_owned(),
                n => format!("{n} times"),
            };
            let room = col - p.measure(&dim, &times) - 10.0 * k;
            let lw = p.measure(&text, &left).min(room);
            let lr = Rect::new(r.x, r.y, lw, r.h);
            let left = p.fit(&text, &left, lw);
            p.text_in(&text, lr, Align::Left, &left);
            p.fill(
                Rect::new(lr.x, lr.bottom() - 2.0 * k, lr.w, 1.0 * k),
                ctx.colours.text(),
            );
            p.text_in(&dim, r, Align::Right, &times);
            if ctx.over(&lr) && ctx.input.clicked(&lr) {
                link = Some(place.clone());
            }
        }
        if let Some(place) = link {
            self.show_monster_place(m, &place, ctx.time);
        }
        #[allow(clippy::cast_precision_loss)]
        let used = rows.len().max(m.places.len().min(rows.len().max(4))) as f32;
        y += used * row_h + 12.0 * k;
        let most = m
            .dealt
            .iter()
            .chain(&m.taken)
            .map(|t| t.total / u64::from(t.hits.max(1)))
            .max()
            .unwrap_or(1)
            .max(1);
        p.text(&section, area.x, y, "YOUR ATTACKS ON IT");
        y += 22.0 * k;
        // What the weakness table says gets through, above what the player's own blows did.
        let weak = self
            .monsters_view
            .weakness
            .as_ref()
            .filter(|(n, _)| self.monster_weaknesses && m.name.eq_ignore_ascii_case(n))
            .map(|(_, w)| w.clone());
        if let Some(w) = &weak {
            p.text(&text, area.x, y, &p.fit(&text, w, area.w));
            y += 18.0 * k;
        }
        self.monsters_view.weakness_drawn = weak;
        y = hit_table(p, ctx, area, y, &m.dealt, most, true);
        if let Some(line) = misses(
            Monster::evaded(m.your_blows, m.it_evaded),
            m.it_resisted,
            true,
        ) {
            p.text(&dim, area.x, y, &line);
            y += 18.0 * k;
        }
        y += 8.0 * k;
        p.text(&section, area.x, y, "ITS ATTACKS ON YOU");
        y += 22.0 * k;
        y = hit_table(p, ctx, area, y, &m.taken, most, false);
        if let Some(line) = misses(
            Monster::evaded(m.its_blows, m.you_evaded),
            m.you_resisted,
            false,
        ) {
            p.text(&dim, area.x, y, &line);
            y += 18.0 * k;
        }
        self.monsters_view.pane.end(p, area, y);
    }

    /// The Loot: every item found, the pyreals a corpse, and the last corpse.
    fn monster_loot(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        m: &Monster,
    ) {
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 16.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let text = TextStyle::new(Family::Body, 12.5, ctx.colours.text()).edge(ctx.colours.edge());
        let mut y = area.y;
        if m.corpses == 0 {
            for line in p.wrap(&dim, "Open a corpse to record its loot.", area.w) {
                p.text(&dim, area.x, y, &line);
                y += 16.0 * k;
            }
            return;
        }
        let kills = match m.kills {
            1 => "of 1 kill".to_owned(),
            n => format!("of {n} kills"),
        };
        let opened = match m.corpses {
            1 => format!("From the 1 corpse you opened, {kills}."),
            n => format!("From the {n} corpses you opened, {kills}."),
        };
        for line in p.wrap(
            &dim,
            &format!("{opened} Each corpse counts once, when you open it."),
            area.w,
        ) {
            p.text(&dim, area.x, y, &line);
            y += 16.0 * k;
        }
        y += 8.0 * k;
        // The columns: item, found, corpses, chance, and a bar.
        let cols = [0.0, 0.38, 0.5, 0.62];
        let at = |i: usize| area.x + area.w * cols[i];
        for (i, head) in ["Item", "Found", "Corpses", "Chance"].iter().enumerate() {
            p.text(&dim, at(i), y, head);
        }
        y += 18.0 * k;
        let mut lines: Vec<(String, u64, u32, u32)> = Vec::new();
        if m.pyreals > 0 {
            lines.push(("Pyreals".into(), m.pyreals, m.pyreal_corpses, 0xFFFF_CF6A));
        }
        lines.extend(
            m.loot
                .iter()
                .map(|l| (l.name.clone(), l.found, l.corpses, 0xFFE9_E2D2)),
        );
        let tail = 96.0 * k;
        let table = Rect::new(area.x, y, area.w, (area.bottom() - y - tail).max(40.0 * k));
        let row_h = 19.0 * k;
        let rows = kit::ScrollList::begin(
            p,
            ctx,
            table,
            lines.len(),
            row_h,
            &mut self.monsters_view.loot_scroll,
        );
        for (i, (name, found, corpses, colour)) in lines.iter().enumerate() {
            let Some(r) = rows.row(i, row_h) else {
                continue;
            };
            let pct = corpses * 100 / m.corpses.max(1);
            p.text_in(
                &text,
                Rect::new(at(0), r.y, at(1) - at(0) - 8.0 * k, r.h),
                Align::Left,
                &p.fit(&text, name, at(1) - at(0) - 8.0 * k),
            );
            p.text_in(
                &text,
                Rect::new(at(1), r.y, at(2) - at(1), r.h),
                Align::Left,
                &grouped(*found),
            );
            p.text_in(
                &text,
                Rect::new(at(2), r.y, at(3) - at(2), r.h),
                Align::Left,
                &corpses.to_string(),
            );
            p.text_in(
                &text,
                Rect::new(at(3), r.y, 50.0 * k, r.h),
                Align::Left,
                &format!("{pct}%"),
            );
            let bar = Rect::new(
                at(3) + 52.0 * k,
                r.y + 6.0 * k,
                r.right() - at(3) - 60.0 * k,
                6.0 * k,
            );
            p.fill(bar, 0xFF12_1415);
            #[allow(clippy::cast_precision_loss)]
            p.fill(
                Rect::new(bar.x, bar.y, bar.w * pct.min(100) as f32 / 100.0, bar.h),
                *colour,
            );
        }
        rows.end(p, ctx);
        y = table.bottom() + 8.0 * k;
        p.fill(Rect::new(area.x, y, area.w, 1.0 * k), 0x60C8_B27A);
        y += 8.0 * k;
        let each = m.pyreals / u64::from(m.corpses);
        let r = Rect::new(area.x, y, area.w, 18.0 * k);
        p.text_in(&dim, r, Align::Left, "Pyreals a corpse");
        p.text_in(
            &text,
            r,
            Align::Right,
            &format!("{each} on average, {} at most", grouped(m.most_pyreals)),
        );
        y += 26.0 * k;
        if let Some(c) = &m.last_corpse {
            p.text(&section, area.x, y, "LAST CORPSE");
            y += 20.0 * k;
            let mut words = ago(state.wall.saturating_sub(c.at));
            if let Some((ns, ew)) = c.place {
                words.push_str(&format!(" at {}", coords(ns, ew)));
            }
            let held: Vec<String> = c
                .items
                .iter()
                .map(|(n, c)| {
                    if *c > 1 {
                        format!("{c} {n}")
                    } else {
                        n.clone()
                    }
                })
                .collect();
            let held = if held.is_empty() {
                "nothing".to_owned()
            } else {
                held.join(", ")
            };
            for line in p.wrap(&text, &format!("{}: {held}.", capital(&words)), area.w) {
                if y > area.bottom() - 14.0 * k {
                    break;
                }
                p.text(&text, area.x, y, &line);
                y += 16.0 * k;
            }
        }
    }
}

/// The areas of a thing the map draws, the most found first.
fn found_areas(t: &Thing) -> Vec<&Area> {
    let mut areas: Vec<&Area> = t.areas.iter().filter(|a| a.shown()).collect();
    areas.sort_by(|a, b| b.seen.cmp(&a.seen).then(b.last.cmp(&a.last)));
    areas
}

/// The things the On the Ground list shows, in its order: those found twice in one place whose
/// name holds `search`, by `sort`.
#[must_use]
pub fn things_listed<'a>(
    all: impl Iterator<Item = &'a Thing>,
    search: &str,
    sort: Sort,
) -> Vec<&'a Thing> {
    let search = search.trim().to_lowercase();
    let last = |t: &Thing| {
        t.areas
            .iter()
            .filter(|a| a.shown())
            .map(|a| a.last)
            .max()
            .unwrap_or(0)
    };
    let mut out: Vec<&Thing> = all
        .filter(|t| t.areas.iter().any(Area::shown))
        .filter(|t| search.is_empty() || t.name.to_lowercase().contains(&search))
        .collect();
    out.sort_by(|a, b| {
        match sort {
            Sort::Recent => last(b).cmp(&last(a)),
            Sort::Kills | Sort::Name => std::cmp::Ordering::Equal,
        }
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

impl Windows {
    /// The Items list: the things found lying on the ground, the search, the sorts, and a row each.
    fn thing_list(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        list: Rect,
    ) {
        let k = p.scale;
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let search = Rect::new(
            list.x + 6.0 * k,
            list.y + 6.0 * k,
            list.w - 12.0 * k,
            24.0 * k,
        );
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.monsters_view.search,
            &mut self.typing_field,
            SEARCH_FIELD,
            "Search items",
        );
        let cy = search.bottom() + 6.0 * k;
        let sorts = [("Recent", Sort::Recent), ("Name", Sort::Name)];
        let current = self.monsters_view.sort;
        // The list has no kills, so Kills shows as Recent.
        self.sort_buttons(p, ctx, list.x + 6.0 * k, cy, &sorts, |s| {
            s == current || (s == Sort::Recent && current == Sort::Kills)
        });
        let foot = 22.0 * k;
        let rows_r = Rect::new(
            list.x,
            cy + 30.0 * k,
            list.w,
            list.bottom() - cy - 30.0 * k - foot,
        );
        let shown: Vec<Thing> = things_listed(
            self.monsters.ground.by_name.values(),
            &self.monsters_view.search,
            self.monsters_view.sort,
        )
        .into_iter()
        .cloned()
        .collect();
        if self.monsters_view.chosen_thing.is_none() {
            self.monsters_view.chosen_thing = shown.first().map(|t| t.name.clone());
        }
        let rows = kit::ScrollList::begin(
            p,
            ctx,
            rows_r,
            shown.len(),
            40.0 * k,
            &mut self.monsters_view.list_scroll,
        );
        for (i, t) in shown.iter().enumerate() {
            let Some(row) = rows.row(i, 38.0 * k) else {
                continue;
            };
            let on = self
                .monsters_view
                .chosen_thing
                .as_ref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&t.name));
            if on || ctx.input.hover(&row) {
                kit::list_highlight(p, row, on);
            }
            let tx = row.x + 22.0 * k;
            let room = row.right() - tx - 6.0 * k;
            p.text(&name, tx, row.y + 2.0 * k, &p.fit(&name, &t.name, room));
            let areas = found_areas(t);
            let found: u32 = areas.iter().map(|a| a.seen).sum();
            let last = areas.iter().map(|a| a.last).max().unwrap_or(0);
            let line = format!(
                "Found {}, {}",
                match found {
                    1 => "once".to_owned(),
                    n => format!("{n} times"),
                },
                ago(state.wall.saturating_sub(last))
            );
            p.text(&dim, tx, row.y + 20.0 * k, &p.fit(&dim, &line, room));
            if ctx.over(&row) && ctx.input.clicked(&row) && !on {
                self.monsters_view.chosen_thing = Some(t.name.clone());
            }
        }
        rows.end(p, ctx);
        let count = match shown.len() {
            1 => "1 item found".to_owned(),
            n => format!("{n} items found"),
        };
        p.text_in(
            &dim,
            Rect::new(
                list.x + 10.0 * k,
                list.bottom() - foot,
                list.w - 20.0 * k,
                foot,
            ),
            Align::Left,
            &count,
        );
    }

    /// A thing's page: its name, how often it was found, the places it was found in, and its
    /// spawn regions put on the map.
    fn thing_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        pane: Rect,
    ) {
        let k = p.scale;
        let big =
            TextStyle::new(Family::Heading, 24.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let section =
            TextStyle::new(Family::Heading, 16.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let text = TextStyle::new(Family::Body, 12.5, ctx.colours.text()).edge(ctx.colours.edge());
        let chosen = self
            .monsters_view
            .chosen_thing
            .as_ref()
            .and_then(|n| self.monsters.ground.by_name.get(&n.to_lowercase()))
            .filter(|t| t.areas.iter().any(Area::shown))
            .cloned();
        let Some(t) = chosen else {
            let words = if things_listed(self.monsters.ground.by_name.values(), "", Sort::Name)
                .is_empty()
            {
                "Items lying on the ground are listed here once a second one turns up in the same place."
            } else {
                "Choose an item to see where it was found."
            };
            for (i, line) in p.wrap(&dim, words, pane.w - 40.0 * k).iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
                let r = Rect::new(
                    pane.x,
                    pane.y + pane.h / 2.0 - 16.0 * k + i as f32 * 16.0 * k,
                    pane.w,
                    16.0 * k,
                );
                p.text_in(&dim, r, Align::Centre, line);
            }
            return;
        };
        let x = pane.x + 14.0 * k;
        p.text(
            &big,
            x,
            pane.y + 10.0 * k,
            &p.fit(&big, &t.name, pane.w - 28.0 * k),
        );
        let areas = found_areas(&t);
        let found: u32 = areas.iter().map(|a| a.seen).sum();
        let last = areas.iter().map(|a| a.last).max().unwrap_or(0);
        let times = match (found, areas.len()) {
            (1, _) => "Found once.".to_owned(),
            (n, 1) => format!("Found {n} times in one place."),
            (n, places) => format!("Found {n} times in {places} places."),
        };
        let when = format!("Last found {}.", ago(state.wall.saturating_sub(last)));
        let rr = Self::regions_button_rect(p, pane);
        let line = p.fit(&dim, &format!("{times} {when}"), rr.x - 8.0 * k - x);
        p.text(&dim, x, pane.y + 42.0 * k, &line);
        let most = areas.first().map(|a| a.centre());
        self.spawn_button(p, ctx, rr, &t.name, true, most);
        let mut y = pane.y + 66.0 * k;
        p.text(&section, x, y, "WHERE FOUND");
        y += 22.0 * k;
        let row_h = 17.0 * k;
        let foot = self.pane_foot(p, ctx, pane);
        let col = (pane.w - 28.0 * k) / 2.0;
        let listed = Rect::new(x, y, col, foot.y - y);
        let found_in = self.monsters_view.found_pane.begin(p, ctx, listed, &t.name);
        let col = found_in.w;
        y = found_in.y;
        let mut link = None;
        for a in &areas {
            let r = Rect::new(x, y, col, row_h);
            let (ns, ew) = a.centre();
            let at = coords(ns, ew);
            let lw = p.measure(&text, &at);
            let lr = Rect::new(r.x, r.y, lw, r.h);
            p.text_in(&text, lr, Align::Left, &at);
            p.fill(
                Rect::new(lr.x, lr.bottom() - 2.0 * k, lr.w, 1.0 * k),
                ctx.colours.text(),
            );
            let n = match a.seen {
                1 => "once".to_owned(),
                n => format!("{n} times"),
            };
            p.text_in(&dim, r, Align::Right, &n);
            if ctx.over(&lr) && ctx.input.clicked(&lr) {
                link = Some((ns, ew));
            }
            y += row_h;
        }
        self.monsters_view.found_pane.end(p, found_in, y);
        // Show on Map.
        let show = "Show on Map";
        let sw = kit::button_label_width(p, show) + 24.0 * k;
        let sr = Rect::new(
            foot.right() - 12.0 * k - sw,
            foot.bottom() - 34.0 * k,
            sw,
            26.0 * k,
        );
        if kit::button(p, ctx, sr, show, !areas.is_empty()) {
            link = areas.first().map(|a| a.centre());
        }
        if let Some((ns, ew)) = link {
            self.show_place_on_map(
                (f64::from(ns), f64::from(ew)),
                Some(t.name.clone()),
                ctx.time,
            );
        }
    }
}

/// `s` with its first letter a capital.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A table of hits by type: type, hits, average, highest and a bar; where it ends.
fn hit_table(
    p: &mut Painter<'_>,
    ctx: &Ctx<'_>,
    area: Rect,
    mut y: f32,
    tallies: &[Tally],
    most: u64,
    head: bool,
) -> f32 {
    let k = p.scale;
    let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
    let text = TextStyle::new(Family::Body, 12.5, ctx.colours.text()).edge(ctx.colours.edge());
    let cols = [0.0, 0.2, 0.32, 0.46];
    let at = |i: usize| area.x + area.w * cols[i];
    if tallies.is_empty() {
        p.text(&dim, area.x, y, "No hits recorded yet.");
        return y + 18.0 * k;
    }
    if head {
        for (i, h) in ["Type", "Hits", "Average", "Highest"].iter().enumerate() {
            p.text(&dim, at(i), y, h);
        }
        y += 17.0 * k;
    }
    for t in tallies.iter().take(4) {
        let avg = t.total / u64::from(t.hits.max(1));
        p.text(&text, at(0), y, t.kind.name());
        p.text(&text, at(1), y, &t.hits.to_string());
        p.text(&text, at(2), y, &avg.to_string());
        p.text(&text, at(3), y, &t.highest.to_string());
        let bar = Rect::new(area.x + area.w * 0.6, y + 5.0 * k, area.w * 0.4, 6.0 * k);
        p.fill(bar, 0xFF12_1415);
        let colour = if head { t.kind.colour() } else { 0xFFFF_3B30 };
        #[allow(clippy::cast_precision_loss)]
        p.fill(
            Rect::new(bar.x, bar.y, bar.w * avg as f32 / most as f32, bar.h),
            colour,
        );
        y += 17.0 * k;
    }
    y + 2.0 * k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, kills: u32, last: u64) -> Monster {
        Monster {
            name: name.into(),
            kills,
            last_seen: last,
            ..Monster::default()
        }
    }

    #[test]
    fn monsters_on_the_radar_come_first_then_the_sort() {
        let all = [
            m("Reedshark", 4, 50),
            m("Drudge Prowler", 37, 100),
            m("Banderling Scout", 0, 10),
        ];
        let near = |x: &Monster| x.name == "Banderling Scout";
        let names = |v: Vec<&Monster>| v.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(listed(all.iter(), &near, "", Sort::Recent)),
            ["Banderling Scout", "Drudge Prowler", "Reedshark"]
        );
        assert_eq!(
            names(listed(all.iter(), &|_| false, "", Sort::Kills)),
            ["Drudge Prowler", "Reedshark", "Banderling Scout"]
        );
        assert_eq!(
            names(listed(all.iter(), &|_| false, "shark", Sort::Name)),
            ["Reedshark"]
        );
    }

    #[test]
    fn misses_are_said_in_plain_sentences() {
        assert_eq!(
            misses(Some(14), 3, true).as_deref(),
            Some("It evaded 14% of your blows and resisted your spells 3 times.")
        );
        assert_eq!(
            misses(Some(22), 0, false).as_deref(),
            Some("You evaded 22% of its blows.")
        );
        assert_eq!(misses(None, 0, true), None);
        assert_eq!(ago(30), "just now");
        assert_eq!(ago(7_200), "2 hours ago");
        assert_eq!(coords(-31.42, 13.2), "31.4S, 13.2E");
    }
}
