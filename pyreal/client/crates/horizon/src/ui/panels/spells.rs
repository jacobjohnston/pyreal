//! The Spellbook window: the spells of each school, a search over their names, the chosen spell's
//! details as the game's spell examination words them (with its components' icons), and what can
//! be done with it: put it on the current spell bar (a double-click or a drag to a slot of the
//! bar does the same, as the game's spellbook does), or forget it after a question.
//!
//! The spellbook's level filter is the game's, kept by the server: a level switched off hides its
//! spells, on worlds whose spellbook has a filter. The tabs follow the world's era: Void magic only where the world has it, a Create
//! Spell tab where it has spell research, and a Research tab of level VIII scrolls where it has
//! level VIII spells.

use crate::art::AcArt as _;
use pyreal_client_contract::UiRequest;
use pyreal_presentation::spell as words;

use super::Windows;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The schools, as the tabs name them, with the game's school numbers.
const SCHOOLS: [(&str, u32); 5] = [
    ("War", 1),
    ("Life", 2),
    ("Item", 3),
    ("Creature", 4),
    ("Void", 5),
];

/// What a tab of the Spellbook shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    School(usize),
    Components,
    Research,
    /// Level VIII scrolls from components, where the world has level VIII spells.
    Scrolls,
    /// The plugins' commands, while they have any.
    Plugins,
}

/// The tabs this world offers, in order; `scrolls` while the run controller lists level VIII
/// scrolls.
fn tabs(state: &GameState, scrolls: bool) -> Vec<(&'static str, Tab)> {
    let w = &state.world_services;
    let void = !state.in_world || w.era_ui.void_magic;
    let mut out: Vec<(&'static str, Tab)> = SCHOOLS
        .iter()
        .enumerate()
        .filter(|(_, (_, school))| *school != 5 || void)
        .map(|(i, (name, _))| (*name, Tab::School(i)))
        .collect();
    out.push(("Components", Tab::Components));
    if w.features.spell_research && state.in_world {
        out.push((pyreal_ui_logic::panels::research::TAB_TEXT, Tab::Research));
    } else if scrolls && state.in_world && w.era_ui.spell_level_eight {
        out.push((super::scribe::TAB_TEXT, Tab::Scrolls));
    }
    out
}

/// The level filters, as the spellbook names them.
const LEVELS: [&str; 8] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"];

/// The text box the spell search is typed into.
const SEARCH_FIELD: u32 = 60;

/// The share of the window's width the spell list takes; the chosen spell's details have the
/// rest.
const LIST_SHARE: f32 = 0.47;

/// The search box's height, in layout units: room for its text above and below.
const SEARCH_H: f32 = 34.0;

/// How far the spell list starts below the top of the window's body, in layout units: under the
/// tabs and the search box.
const LIST_TOP: f32 = 74.0;

/// How far the row of level filters sits below the list's top, in layout units: the list starts
/// that much lower where the world has the filter.
const LEVELS_H: f32 = 26.0;

/// The room under the list and the details, in layout units.
const LIST_FOOT: f32 = 4.0;

/// The row of level filters in the Spellbook's `body`, at scale `k`: under the search box.
#[must_use]
pub fn spell_level_row(body: Rect, k: f32) -> Rect {
    Rect::new(body.x, body.y + (LIST_TOP - 2.0) * k, body.w, 20.0 * k)
}

/// The spell list in the Spellbook's `body`, at scale `k`: under the row of level filters where
/// the world has them, else under the search box.
#[must_use]
pub fn spell_list_rect(body: Rect, k: f32, level_filters: bool) -> Rect {
    let top = if level_filters {
        LIST_TOP + LEVELS_H
    } else {
        LIST_TOP
    };
    Rect::new(
        body.x,
        body.y + top * k,
        body.w * LIST_SHARE,
        body.h - (top + LIST_FOOT) * k,
    )
}

/// Whether the level filter's All switch is ticked: every level offered is shown.
fn all_levels_on(mask: u32, offered: u32) -> bool {
    offered != 0 && mask & offered == offered
}

/// The game's filter after All is clicked: every offered level cleared when All is ticked, else
/// every one set. The school bits stay as they are.
fn all_levels_clicked(mask: u32, offered: u32) -> u32 {
    if all_levels_on(mask, offered) {
        mask & !offered
    } else {
        mask | offered
    }
}

/// Where each of a row's switches starts, from its left edge: the first at the edge, the last
/// ending at `row_w`, the gaps between them equal and at least `min_gap`.
fn spread(widths: &[f32], row_w: f32, min_gap: f32) -> Vec<f32> {
    let used: f32 = widths.iter().sum();
    #[allow(clippy::cast_precision_loss)]
    let gap = if widths.len() > 1 {
        ((row_w - used) / (widths.len() - 1) as f32).max(min_gap)
    } else {
        0.0
    };
    let mut x = 0.0;
    widths
        .iter()
        .map(|w| {
            let at = x;
            x += w + gap;
            at
        })
        .collect()
}

/// The level a search word names, written as the spellbook writes levels (`viii`) or as a
/// number (`8`).
fn level_word(word: &str) -> Option<u32> {
    let w = word.to_ascii_lowercase();
    LEVELS
        .iter()
        .position(|l| l.eq_ignore_ascii_case(&w))
        .or_else(|| {
            w.parse::<usize>()
                .ok()
                .filter(|n| (1..=LEVELS.len()).contains(n))
                .map(|n| n - 1)
        })
        .and_then(|i| u32::try_from(i + 1).ok())
}

/// The chat line Add to Bar gives outside the magic stance, where the spell bar is hidden.
fn added_to_bar_text(state: &GameState, spell_id: u32, tab: usize) -> String {
    let name = state
        .spells
        .iter()
        .find(|s| s.id == spell_id)
        .map_or("The spell", |s| s.name.as_str());
    format!(
        "{name} is on spell bar {}. The spell bar shows in the magic stance.",
        tab + 1
    )
}

/// Whether a spell matches the search `needle`: every word of the needle must be a level the
/// spell is (`viii`, `8`), or begin a word of its name or its school, ignoring case. A level
/// word that also begins a name ("i", "v") finds either. An empty needle matches every spell.
#[must_use]
pub fn search_matches(name: &str, level: u32, school: &str, needle: &str) -> bool {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .chain(school.split_whitespace())
        .filter(|w| !w.is_empty() && level_word(w).is_none())
        .map(str::to_lowercase)
        .collect();
    needle.split_whitespace().all(|word| {
        let lower = word.to_lowercase();
        level_word(word) == Some(level) || words.iter().any(|w| w.starts_with(&lower))
    })
}

/// At most this many spells arriving at once are spells learned and shown; more is the spellbook
/// being sent whole.
const LEARNED_AT_ONCE: usize = 3;

impl Windows {
    /// Out of the world: the next character's spellbook is not spells learned, nor its quests
    /// the last one's.
    pub(crate) fn forget_character(&mut self) {
        self.known_spells = None;
        self.tracker.forget_session();
        self.xp_tracker.rates.left_world();
        self.asked_quests.clear();
        self.asked_note = None;
    }

    /// A spell learned (from a scroll or by spell research) opens the Spellbook on its school's
    /// tab with it chosen, its search cleared so it shows.
    pub(super) fn follow_learned_spells(&mut self, ctx: &Ctx<'_>, state: &GameState) {
        if !state.in_world || state.spells.is_empty() {
            if !state.in_world {
                self.known_spells = None;
            }
            return;
        }
        let ids: std::collections::BTreeSet<u32> = state.spells.iter().map(|s| s.id).collect();
        if let Some(known) = &self.known_spells {
            let learned: Vec<&crate::ui::game::Spell> = state
                .spells
                .iter()
                .filter(|s| !known.contains(&s.id))
                .collect();
            if let Some(spell) = learned.last().filter(|_| learned.len() <= LEARNED_AT_ONCE) {
                let school = SCHOOLS.iter().position(|(_, n)| *n == spell.school);
                if let Some(tab) = school.and_then(|i| {
                    tabs(state, self.automation.view.scribe.is_some())
                        .iter()
                        .position(|(_, t)| *t == Tab::School(i))
                }) {
                    self.actions_tab = tab;
                    self.actions_selected = Some(spell.id);
                    self.spell_search.clear();
                    if !self.is_open(super::WindowId::Actions) {
                        self.open(super::WindowId::Actions, ctx.time);
                    }
                }
            }
        }
        self.known_spells = Some(ids);
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn actions(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let mut offered = tabs(state, self.automation.view.scribe.is_some());
        if !self.plugins.frame.commands.is_empty() {
            offered.push(("Plugins", Tab::Plugins));
        }
        if std::mem::take(&mut self.actions_to_components) {
            if let Some(i) = offered.iter().position(|(_, t)| *t == Tab::Components) {
                self.actions_tab = i;
            }
        }
        if std::mem::take(&mut self.actions_to_research) {
            if let Some(i) = offered.iter().position(|(_, t)| *t == Tab::Scrolls) {
                self.actions_tab = i;
            }
        }
        let labels: Vec<&str> = offered.iter().map(|(n, _)| *n).collect();
        self.actions_tab = self.actions_tab.min(offered.len() - 1);
        kit::tabs_on(
            p,
            ctx,
            Rect::new(body.x, body.y, body.w, 26.0 * k),
            kit::window_page(p, body),
            &labels,
            &mut self.actions_tab,
        );
        let tab = offered[self.actions_tab.min(offered.len() - 1)].1;
        if tab != Tab::Components {
            self.leave_components(state, out);
        }
        let school_tab = match tab {
            Tab::Components => {
                self.components(p, ctx, state, body, out);
                return;
            }
            Tab::Research => {
                self.research(p, ctx, state, body, out);
                return;
            }
            Tab::Scrolls => {
                self.research_tab(p, ctx, state, body, out);
                return;
            }
            Tab::Plugins => {
                self.plugin_commands(p, ctx, body, out);
                return;
            }
            Tab::School(i) => i,
        };
        let (school_name, school) = SCHOOLS[school_tab];
        // The tab is the school: of the game's filter only the levels apply, and none at all
        // on a world whose spellbook has no filter.
        let w = &state.world_services;
        let levels = if !state.in_world || w.era_ui.spell_filter_panel {
            w.spell_filters
        } else {
            u32::MAX
        };
        // The search box across the window under the tabs.
        let search = Rect::new(body.x, body.y + 32.0 * k, body.w, SEARCH_H * k);
        kit::filter_box(
            p,
            ctx,
            search,
            &mut self.spell_search,
            &mut self.typing_field,
            SEARCH_FIELD,
            "Search",
        );
        let needle = self.spell_search.clone();
        let mut spells: Vec<_> = state
            .spells
            .iter()
            .filter(|s| s.school == school)
            .filter(|s| levels & pyreal_client_contract::spellbook::level_mask(s.level) != 0)
            .filter(|s| search_matches(&s.name, s.level, school_name, &needle))
            .collect();
        spells.sort_by(|a, b| a.level.cmp(&b.level).then(a.name.cmp(&b.name)));
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The level filters under the search box, where the world has them.
        let filters = !state.in_world || w.era_ui.spell_filter_panel;
        if filters {
            self.spell_filters(p, ctx, state, spell_level_row(body, k), out);
        }
        let area = spell_list_rect(body, k, filters);
        let row_h = 40.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * spells.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.actions_scroll);
        // While the list scrolls, the rows stop short of its bar.
        let bar = if content > area.h {
            kit::scrollbar_width(p).map_or(8.0 * k, |w| (w + 4.0) * k)
        } else {
            8.0 * k
        };
        p.list.push_clip(area);
        if spells.is_empty() {
            p.text(
                &dim,
                area.x + 10.0 * k,
                area.y + 4.0 * k,
                "No spells shown.",
            );
        }
        // The pad's focus starts on the first spell in sight, not the search box above.
        let mut homed = false;
        for (i, s) in spells.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let row = Rect::new(
                area.x,
                area.y + i as f32 * row_h - offset,
                area.w - bar,
                row_h - 2.0 * k,
            );
            if row.bottom() < area.y || row.y > area.bottom() {
                continue;
            }
            let visible = Rect::new(
                row.x,
                row.y.max(area.y),
                row.w,
                row.bottom().min(area.bottom()) - row.y.max(area.y),
            );
            if !homed && row.y >= area.y {
                ctx.input.nav.home(visible);
                homed = true;
            }
            let on = self.actions_selected == Some(s.id);
            if on || ctx.input.hover(&visible) {
                crate::ui::pregame::list_highlight(p, row, on);
            }
            let icon_r = Rect::new(row.x + 4.0 * k, row.y + 2.0 * k, 34.0 * k, 34.0 * k);
            if let Some(icon) = p
                .art
                .ac_spell(s.ac_icon, s.icon_power, s.bitfield)
                .or_else(|| p.art.ac_icon(s.ac_icon))
            {
                p.sprite(&icon, icon_r, WHITE);
            }
            // The name and the level as one block, centred on the icon.
            // Cut short to stop before the row's end.
            let room = row.right() - icon_r.right() - 14.0 * k;
            let shown = p.fit(&name, &s.name, room);
            p.text(&name, icon_r.right() + 10.0 * k, row.y + 0.5 * k, &shown);
            // A name cut short is given whole under the pointer.
            if shown != s.name && ctx.over(&visible) {
                self.tip = Some((s.name.clone(), Vec::new()));
            }
            p.text(
                &dim,
                icon_r.right() + 10.0 * k,
                row.y + 17.5 * k,
                &format!("Level {}", s.level),
            );
            if ctx.input.double_clicked(&visible) {
                *ctx.drag = None;
                self.actions_selected = Some(s.id);
                out.requests.extend(self.add_to_bar(state, s.id));
            } else if ctx.input.right_clicked(&visible) {
                // A right-click identifies the spell, in a window of its own.
                self.ask(super::info::Ask::Spell(s.id), ctx.time);
            } else if ctx.over(&visible) && ctx.input.clicked(&visible) {
                self.actions_selected = Some(s.id);
                // With the pad, choosing a spell takes the focus on to Add to Bar and Forget.
                self.focus_spell_details = ctx.input.pad.mode.is_some();
                // Pressed, it can be dragged to a spell bar slot (with the mouse; the pad adds
                // it to a bar from its details).
                *ctx.drag = ctx.input.pad.mode.is_none().then_some(crate::ui::Drag {
                    item: pyreal_primitives::ObjectId(0),
                    look: None,
                    spell_look: Some((s.icon_power, s.bitfield)),
                    from_shortcut: None,
                    icon: Some(s.ac_icon),
                    origin: ctx.input.mouse,
                    active: false,
                    on_click: None,
                    spell: Some(s.id),
                    from_spell_slot: None,
                    component: false,
                    stance: None,
                    command: None,
                    button: None,
                });
            }
        }
        p.list.pop_clip();
        // The chosen spell's details.
        out.examine_spell = self.actions_selected;
        let pane = Rect::new(
            area.right() + 12.0 * k,
            area.y,
            body.right() - area.right() - 12.0 * k,
            area.h,
        );
        kit::panel(p, pane, 0.5);
        let Some(id) = self.actions_selected else {
            p.text_in(&dim, pane, Align::Centre, "Choose a spell.");
            return;
        };
        let Some((_, d)) = state.spell_detail.as_ref().filter(|(sid, _)| *sid == id) else {
            return;
        };
        // The details keep clear of the pane's frame.
        let (left, top, right, bottom) = kit::panel_inset(p);
        let x = pane.x + left;
        let w = pane.w - left - right;
        let buttons_y = pane.bottom() - bottom - 28.0 * k;
        self.spell_details(
            p,
            ctx,
            state,
            (id, d),
            Rect::new(x, pane.y + top, w, buttons_y - pane.y - top),
            &[],
        );
        let bw = (w - 8.0 * k) / 2.0;
        let add = Rect::new(x, buttons_y, bw, 28.0 * k);
        if std::mem::take(&mut self.focus_spell_details) {
            ctx.input.nav.want_focus(add);
        }
        if kit::button(p, ctx, add, "Add to Bar", true) {
            // In gamepad mode the spell goes to a cross hotbar, through the bind-to-hotbar notice.
            if ctx.input.pad.mode.is_some() {
                out.bind_to_hotbar = Some(crate::ui::hud::cross::CrossBind::Spell(id));
            } else {
                out.requests.extend(self.add_to_bar(state, id));
            }
        }
        if kit::button(
            p,
            ctx,
            Rect::new(x + bw + 8.0 * k, buttons_y, bw, 28.0 * k),
            "Forget",
            true,
        ) {
            self.forget_asked = Some(id);
        }
    }

    /// A spell's details as the game's spell examination words them, in `r`: its icon and name,
    /// its school, mana, duration and range, then `extra` lines, a red line when its school is
    /// untrained, its description, and the
    /// components it burns in a row of their icons at the foot of `r`.
    pub(super) fn spell_details(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &Ctx<'_>,
        state: &GameState,
        (id, d): (u32, &pyreal_client_contract::view::SpellExamineView),
        r: Rect,
        extra: &[String],
    ) {
        let k = p.scale;
        let head = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(ctx.colours.edge());
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let (x, w) = (r.x, r.w);
        let mut y = r.y;
        let known = state.spells.iter().find(|s| s.id == id);
        let icon = d.icon.and_then(|i| {
            known
                .and_then(|s| p.art.ac_spell(i.0, s.icon_power, s.bitfield))
                .or_else(|| p.art.ac_icon(i.0))
        });
        if let Some(icon) = icon {
            p.sprite(&icon, Rect::new(x, y, 40.0 * k, 40.0 * k), WHITE);
        }
        for (i, l) in p
            .wrap(&head, &d.name, w - 50.0 * k)
            .iter()
            .take(2)
            .enumerate()
        {
            #[allow(clippy::cast_precision_loss)]
            p.text(&head, x + 50.0 * k, y + i as f32 * 18.0 * k, l);
        }
        y += 48.0 * k;
        let mut lines = vec![
            words::school_name(d.school).to_owned(),
            words::mana_text(d.base_mana, d.mana_mod),
        ];
        lines.extend(
            known
                .and_then(|s| s.charge)
                .map(|percent| format!("Charge: {percent}%")),
        );
        lines.extend(match state.era {
            Some(era) => pyreal_presentation::spell::duration_text_for(d.duration, era),
            None => words::duration_text(d.duration),
        });
        lines.extend(words::range_text(d.range));
        lines.extend(extra.iter().cloned());
        for l in &lines {
            p.text(&dim, x, y, l);
            y += 17.0 * k;
        }
        if let Some(l) = state.untrained_school_line(d.school) {
            let red = TextStyle::new(Family::Body, 12.0, crate::ui::hud::UNTRAINED_TEXT)
                .edge(ctx.colours.edge());
            p.text(&red, x, y, &l);
            y += 17.0 * k;
        }
        y += 8.0 * k;
        let lh = p.line_height(&name);
        let foot = r.bottom();
        for l in p.wrap(&name, &d.description, w) {
            if y + lh > foot - 60.0 * k {
                break;
            }
            p.text(&name, x, y, &l);
            y += lh;
        }
        // The components the spell burns, as a row of their icons centred at the foot; a
        // component's name is its icon's tip. A component with no icon is left out, as the game's
        // own examination leaves it out.
        let size = 32.0 * k;
        let gap = 4.0 * k;
        let comps_y = foot - size - 8.0 * k;
        let icons: Vec<_> = d
            .components
            .iter()
            .flatten()
            .filter_map(|c| Some((c, c.icon.and_then(|i| p.art.ac_component(i.0))?)))
            .collect();
        let fits = ((w + gap) / (size + gap)).floor().max(0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a count of icons that fit across the pane, small and not negative.
        let shown = icons.len().min(fits as usize);
        #[allow(clippy::cast_precision_loss)]
        let row_w = (shown as f32 * (size + gap) - gap).max(0.0);
        let mut cx = x + (w - row_w) / 2.0;
        for (c, icon) in icons.into_iter().take(shown) {
            let r = Rect::new(cx, comps_y, size, size);
            p.sprite(&icon, r, WHITE);
            if ctx.input.hover(&r) {
                self.tip = Some((c.name.clone(), vec!["Component".into()]));
            }
            cx += size + gap;
        }
    }

    /// The spellbook's level filter: All, then each level the world has. A switch, box and label
    /// alike, flips its level's bit of the game's filter, which the server keeps and the list
    /// follows; All is ticked while every level is and sets or clears them all.
    fn spell_filters(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
        out: &mut Outcome,
    ) {
        use pyreal_client_contract::spellbook::level_mask;
        let k = p.scale;
        let w = &state.world_services;
        let mask = w.spell_filters;
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        if state.in_world && !w.era_ui.spell_filter_panel {
            return;
        }
        let levels: Vec<(&str, u32)> = LEVELS
            .iter()
            .enumerate()
            .map(|(i, label)| (*label, level_mask(u32::try_from(i + 1).unwrap_or(1))))
            .filter(|&(_, bit)| bit != 0 && (!state.in_world || w.era_ui.spell_filter(bit)))
            .collect();
        let offered = levels.iter().fold(0, |m, &(_, bit)| m | bit);
        let switches: Vec<(&str, u32)> = std::iter::once(("All", offered)).chain(levels).collect();
        let box_w = 20.0 * k;
        let text_x = 24.0 * k;
        let widths: Vec<f32> = switches
            .iter()
            .map(|(label, _)| text_x + p.measure(&dim, label))
            .collect();
        for (i, (x, &(label, bits))) in spread(&widths, r.w - 4.0 * k, 4.0 * k)
            .into_iter()
            .zip(&switches)
            .enumerate()
        {
            let at = r.x + x;
            let on = if i == 0 {
                all_levels_on(mask, offered)
            } else {
                mask & bits != 0
            };
            let boxed = kit::checkbox(p, ctx, Rect::new(at, r.y, box_w, r.h), on);
            let label_r = Rect::new(at + box_w + 2.0 * k, r.y, widths[i] - box_w, r.h);
            p.text(&dim, at + text_x, r.y + 2.0 * k, label);
            // The label answers the pointer, but its box is the one stop for the pad.
            let labelled = ctx.over_quiet(&label_r) && ctx.input.clicked(&label_r);
            if boxed.is_some() || labelled {
                let mask = if i == 0 {
                    all_levels_clicked(mask, offered)
                } else if on {
                    mask & !bits
                } else {
                    mask | bits
                };
                out.requests.push(UiRequest::SetSpellbookFilter { mask });
            }
        }
    }

    /// Adds a spell to the end of the open tab; one the tab already holds moves there.
    fn add_to_bar(&self, state: &GameState, spell_id: u32) -> Vec<UiRequest> {
        let tab = self.spell_tab;
        let rows = state.spell_tabs.get(tab).map_or(&[][..], Vec::as_slice);
        let mut out = crate::ui::place_spell(rows, spell_id, rows.len(), tab);
        // The spell bar is hidden outside the magic stance, so the chat says where it went.
        if !out.is_empty() && state.combat_mode != pyreal_client_contract::combat_mode::MAGIC {
            out.push(UiRequest::DisplayChatText {
                feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                channel: pyreal_client_model::chat::text_type::DEFAULT,
                text: added_to_bar_text(state, spell_id, tab),
            });
        }
        out
    }

    /// Whether a window's question is up (forgetting a spell, abandoning a contract, training a
    /// skill, an admin command): it takes every press and key until it is answered, as the game's own questions do.
    #[must_use]
    pub fn questions_open(&self) -> bool {
        self.forget_asked.is_some()
            || self.abandon_asked.is_some()
            || self.delete_asked.is_some()
            || self.group_asked.is_some()
            || self.train_asked.is_some()
            || !self.keep_asked.is_empty()
            || !self.marks.junk_asked.is_empty()
            || self.examine_confirm.is_some()
            || self.dreamweave.deposit_asked
            || self.equipment_sets.delete_asked.is_some()
    }

    /// The windows' questions, asked over everything else once the keys held back for them are
    /// theirs again.
    pub fn questions(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        self.forget_question(p, ctx, state, out);
        self.abandon_question(p, ctx, out);
        self.delete_question(p, ctx, out);
        self.train_question(p, ctx, out);
        self.examine_question(p, ctx, state, out);
        self.dreamweave_question(p, ctx, out);
        self.set_delete_question(p, ctx);
    }

    /// The question before a spell is forgotten.
    pub(super) fn forget_question(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        let Some(id) = self.forget_asked else {
            return;
        };
        let name = state
            .spells
            .iter()
            .find(|s| s.id == id)
            .map_or("this spell", |s| s.name.as_str());
        let text = format!("Forget {name}? You will have to learn it again to cast it.");
        if let Some(b) =
            crate::ui::pregame::dialog_box(p, ctx, "Forget Spell", &text, &["Yes", "No"], true, 0)
        {
            self.forget_asked = None;
            if b == 0 {
                out.requests.push(UiRequest::RemoveSpell { spell_id: id });
                self.actions_selected = None;
            }
        }
    }
}

impl Windows {
    /// The plugins' commands, a row each under the tabs: a slot to put on a cross hotbar
    /// (confirmed, it starts the bind-to-hotbar notice; pressed with the mouse, it is dragged onto
    /// a slot), the command, its plugin and what the plugin says it does.
    fn plugin_commands(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        body: Rect,
        out: &mut Outcome,
    ) {
        use crate::ui::hud::cross::{self, CrossBind, PluginCommand};
        let k = p.scale;
        let commands = self.plugins.frame.commands.clone();
        let area = Rect::new(body.x, body.y + 32.0 * k, body.w, body.h - 32.0 * k);
        let row_h = 44.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * commands.len() as f32;
        let offset = kit::scroll(p, ctx, area, content, &mut self.plugin_commands_scroll);
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.list.push_clip(area);
        for (i, c) in commands.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = area.y + i as f32 * row_h - offset;
            if y + row_h < area.y || y > area.bottom() {
                continue;
            }
            let tile = Rect::new(area.x + 4.0 * k, y + 4.0 * k, 36.0 * k, 36.0 * k);
            let command = PluginCommand::of(&c.plugin, &c.verb);
            let bind = CrossBind::Command(command);
            let pressed = cross::draw_slot(p, ctx, tile, None, Some(bind), false, false, false);
            let text_x = tile.right() + 10.0 * k;
            let room = area.right() - text_x - 24.0 * k;
            let line = p.fit(&name, &format!("/{}  ({})", c.verb, c.plugin), room);
            p.text(&name, text_x, y + 4.0 * k, &line);
            let help = p.fit(&dim, &c.help, room);
            p.text(&dim, text_x, y + 22.0 * k, &help);
            if !pressed {
                continue;
            }
            if ctx.input.pad.mode.is_some() {
                out.bind_to_hotbar = Some(bind);
            } else {
                // Pressed, it can be dragged onto a cross hotbar slot.
                *ctx.drag = Some(crate::ui::Drag {
                    item: pyreal_primitives::ObjectId(0),
                    look: None,
                    spell_look: None,
                    from_shortcut: None,
                    icon: None,
                    origin: ctx.input.mouse,
                    active: false,
                    on_click: None,
                    spell: None,
                    from_spell_slot: None,
                    component: false,
                    stance: None,
                    command: Some(command),
                    button: None,
                });
            }
        }
        p.list.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(research: bool, void: bool) -> GameState {
        let mut state = GameState {
            in_world: true,
            ..GameState::default()
        };
        state.world_services.features = pyreal_primitives::EraFeatures::ALL;
        state.world_services.features.spell_research = research;
        state.world_services.era_ui.void_magic = void;
        state
    }

    #[test]
    fn the_search_takes_a_level_as_a_level_and_other_words_as_the_starts_of_words() {
        let m = |name: &str, level: u32, needle: &str| search_matches(name, level, "Life", needle);
        assert!(m("Strength Self VIII", 8, ""));
        assert!(m("Strength Self VIII", 8, "self viii"));
        assert!(m("Strength Self VIII", 8, "SELF 8"));
        assert!(
            !m("Strength Self I", 1, "self viii"),
            "a level-I spell is not level VIII"
        );
        assert!(!m("Strength Self VI", 6, "self vii"), "VI is not VII");
        assert!(m("Flame Bolt VI", 6, "fla bo"));
        assert!(m("Flame Bolt VI", 6, "life"), "its school");
        assert!(!m("Flame Bolt VI", 6, "frost"));
        assert!(
            !m("Flame Bolt VI", 6, "lame"),
            "words match from their starts"
        );
    }

    /// A word that is both a level and the start of a name ("i", "v", "vi") finds either.
    #[test]
    fn a_level_word_that_starts_a_name_finds_the_name_too() {
        let m = |name: &str, level: u32, needle: &str| search_matches(name, level, "Life", needle);
        assert!(m("Invulnerability Self VI", 6, "i"));
        assert!(m("Imperil Other VI", 6, "i"));
        assert!(m("Vulnerability Other V", 5, "v"));
        assert!(m("Vigor Self III", 3, "vi"));
        assert!(m("Strength Self I", 1, "i"), "still a level");
        assert!(!m("Strength Self II", 2, "i"));
    }

    #[test]
    fn all_ticks_every_level_or_clears_them_and_follows_one_level_switched() {
        use pyreal_client_contract::spellbook::{level_mask, school_mask, DEFAULT_SPELL_FILTERS};
        // A world without level VIII: All counts I to VII.
        let offered = (1..=7).fold(0, |m, l| m | level_mask(l));
        let schools = DEFAULT_SPELL_FILTERS & !(0x1FF << 4);
        let every = schools | offered;
        assert!(all_levels_on(every, offered));
        assert_eq!(
            all_levels_clicked(every, offered),
            schools,
            "ticked: clears every level"
        );
        assert_eq!(
            all_levels_clicked(schools, offered),
            every,
            "none: ticks every level"
        );
        let one_off = every & !level_mask(3);
        assert!(
            !all_levels_on(one_off, offered),
            "one level cleared clears All"
        );
        assert_eq!(
            all_levels_clicked(one_off, offered),
            every,
            "some: ticks every level"
        );
        assert!(
            all_levels_on(one_off | level_mask(3), offered),
            "ticked again, All follows"
        );
        assert_eq!(
            all_levels_clicked(every & !school_mask(1), offered) & school_mask(1),
            0,
            "a school switched off stays off"
        );
    }

    #[test]
    fn the_level_switches_share_the_row_with_equal_gaps() {
        let at = spread(&[40.0, 30.0, 34.0, 46.0], 300.0, 4.0);
        assert_eq!(at, [0.0, 90.0, 170.0, 254.0]);
        assert!(
            (at[3] + 46.0 - 300.0).abs() < 1e-3,
            "the last ends at the row's edge"
        );
        let tight = spread(&[100.0, 100.0], 150.0, 4.0);
        assert_eq!(tight, [0.0, 104.0], "never closer than the least gap");
    }

    #[test]
    fn create_spell_is_offered_only_where_the_world_has_research_and_void_only_with_void_magic() {
        let names = |s: &GameState| {
            tabs(s, false)
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        let eor = names(&world(false, true));
        assert!(eor.contains(&"Void"));
        assert!(!eor.contains(&"Create Spell"));
        let early = names(&world(true, false));
        assert!(!early.contains(&"Void"));
        assert_eq!(
            early[early.len() - 2..],
            ["Components", "Create Spell"],
            "Create Spell after the schools and Components; no page of the stance's controls"
        );
    }

    #[test]
    fn research_is_offered_where_the_world_has_level_viii_spells_and_scrolls_are_listed() {
        let names = |s: &GameState, scrolls: bool| {
            tabs(s, scrolls)
                .into_iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        let mut eor = world(false, true);
        eor.world_services.era_ui.spell_level_eight = true;
        assert_eq!(names(&eor, true).last(), Some(&"Research"));
        assert!(
            !names(&eor, false).contains(&"Research"),
            "not while the run controller lists no scrolls"
        );
        let mut early = world(false, false);
        early.world_services.era_ui.spell_level_eight = false;
        assert!(
            !names(&early, true).contains(&"Research"),
            "February 2005 has no level VIII"
        );
        let mut launch = world(true, false);
        launch.world_services.era_ui.spell_level_eight = false;
        let launch = names(&launch, true);
        assert!(launch.contains(&"Create Spell") && !launch.contains(&"Research"));
    }
}
