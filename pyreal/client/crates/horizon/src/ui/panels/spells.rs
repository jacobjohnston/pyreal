//! The Spellbook window: the spells of each school, a search over their names, the chosen spell's
//! details as the game's spell examination words them (with its components' icons), and what can
//! be done with it: put it on the current spell bar (a double-click or a drag to a slot of the
//! bar does the same, as the game's spellbook does), or forget it after a question.
//!
//! Each school's tab has filters of its own: the levels the world has, then the school's kinds of
//! spell. One switched off hides its spells there. The client keeps them, not the server
//! ([`super::spell_filters`]). The tabs follow the world's era: Void magic only where the world
//! has it, a Create Spell tab where it has spell research, and a Research tab of level VIII
//! scrolls where it has level VIII spells.

use crate::art::AcArt as _;
use pyreal_client_contract::spellbook::SpellTopic;
use pyreal_client_contract::UiRequest;
use pyreal_presentation::spell as words;

use super::spell_filters::{level_bit, Off};
use super::Windows;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The schools, as the tabs name them, with the game's school numbers.
pub(super) const SCHOOLS: [(&str, u32); 5] = [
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
const LEVELS_H: f32 = 38.0;

/// The room under the list and the details, in layout units.
const LIST_FOOT: f32 = 4.0;

/// How far the filters' icons start from the row's left edge, in layout units: over the listed
/// spells' icons.
const FILTERS_AT: f32 = 4.0;

/// The width of All's box and label at the row's right end, in layout units.
const ALL_W: f32 = 46.0;

/// A filter icon's side, in layout units.
const LEVEL_ICON: f32 = 30.0;

/// The side of a mark etched into an orb, in layout units: the size its piece is drawn at.
const MARK: f32 = 32.0;

/// How far a mark sits from the orb's middle, right and down, in layout units: the orbs are lit
/// from the upper left, so their middle looks to be there.
const MARK_SHIFT: f32 = -1.0;

/// The gap between two filter icons, in layout units.
const LEVEL_GAP: f32 = 6.0;

/// The gap between two groups of filters, a line down its middle, in layout units.
const GROUP_GAP: f32 = 17.0;

/// What a level filter switched off is drawn through: dimmed, and a little less under the
/// pointer.
const LEVEL_OFF_TINT: u32 = 0xFF50_5050;
const LEVEL_OFF_HOVER_TINT: u32 = 0xFF80_8080;

/// The filters' icons in the row `r` at scale `k`, from its left end: `groups` of so many squares,
/// the levels first.
#[must_use]
pub fn spell_filter_rects(r: Rect, k: f32, groups: &[usize]) -> Vec<Vec<Rect>> {
    let side = (LEVEL_ICON * k).round();
    let y = (r.y + (r.h - side) / 2.0).round();
    let mut x = r.x + FILTERS_AT * k;
    groups
        .iter()
        .map(|count| {
            let group = (0..*count)
                .map(|_| {
                    let icon = Rect::new(x.round(), y, side, side);
                    x += (LEVEL_ICON + LEVEL_GAP) * k;
                    icon
                })
                .collect();
            x += (GROUP_GAP - LEVEL_GAP) * k;
            group
        })
        .collect()
}

/// All's box and label in the row `r` at scale `k`: at its right end.
#[must_use]
pub fn spell_all_filter_rect(r: Rect, k: f32) -> Rect {
    Rect::new(r.right() - ALL_W * k, r.y, ALL_W * k, r.h)
}

/// The power level whose spell icon background stands for `level`: the one most of the level's
/// spells carry. Levels VI and VII each span two powers; VIII is the tenth.
#[must_use]
pub const fn level_icon_power(level: u32) -> u32 {
    match level {
        7 => 8,
        8 => 10,
        _ => level,
    }
}

/// One level filter at `r`: the level's spell icon background with its numeral etched in, lit
/// while `on` and dimmed while off. Whether it was clicked.
fn level_icon(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    level: u32,
    label: &str,
    on: bool,
) -> bool {
    let ground = p.art.ac_spell_background(level_icon_power(level));
    let piece = format!("icon.numeral-{}", label.to_lowercase());
    orb_switch(p, ctx, r, ground.as_ref(), (&piece, label), on)
}

/// A switch at `r` drawn as an orb with a mark etched in: the piece `mark.0`, or the words
/// `mark.1` without it. Lit while `on` and dimmed while off. Whether it was clicked.
fn orb_switch(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    r: Rect,
    orb: Option<&crate::art::Sprite>,
    mark: (&str, &str),
    on: bool,
) -> bool {
    let k = p.scale;
    let over = ctx.over(&r);
    let tint = match (on, over && ctx.input.down[0], over) {
        (true, true, _) => 0xFFC8_C8C8,
        (true, false, _) => WHITE,
        (false, _, true) => LEVEL_OFF_HOVER_TINT,
        (false, _, false) => LEVEL_OFF_TINT,
    };
    match orb {
        Some(orb) => p.sprite(orb, r, tint),
        None => p.fill(r, 0xFF46_3C2C),
    }
    if let Some(piece) = p.piece(mark.0) {
        // At its own size, so its pixels stay whole.
        let mark = MARK * k;
        let at = |from: f32, side: f32| (from + (side - mark) / 2.0 + MARK_SHIFT * k).round();
        let at = Rect::new(at(r.x, r.w), at(r.y, r.h), mark, mark);
        p.sprite(&piece, at, tint);
    } else {
        let style = TextStyle::new(Family::Heading, 14.0, tint).edge(0xFF00_0000);
        p.text_in(&style, r, Align::Centre, mark.1);
    }
    over && ctx.input.clicked(&r)
}

/// One of a school's own filters: its name, its icon's piece and colour, and what it lets through.
struct SchoolFilter {
    label: &'static str,
    piece: &'static str,
    colour: u32,
    passes: Passes,
}

/// What a school's filter lets through.
#[derive(Clone, Copy)]
enum Passes {
    /// Spells cast on the caster, and a fellowship's.
    Self_,
    /// Spells cast on others, and a fellowship's.
    Other,
    Topic(SpellTopic),
}

impl Passes {
    fn lets(self, s: &crate::ui::game::Spell) -> bool {
        // The bitfield's `SelfTargeted` and `FellowshipSpell`.
        const SELF: u32 = 0x8;
        const FELLOWSHIP: u32 = 0x2000;
        match self {
            Self::Self_ => s.bitfield & (SELF | FELLOWSHIP) != 0,
            Self::Other => s.bitfield & SELF == 0 || s.bitfield & FELLOWSHIP != 0,
            Self::Topic(t) => s.topic == Some(t),
        }
    }
}

const fn filter(
    label: &'static str,
    piece: &'static str,
    colour: u32,
    passes: Passes,
) -> SchoolFilter {
    SchoolFilter {
        label,
        piece,
        colour,
        passes,
    }
}

const fn topic(
    label: &'static str,
    piece: &'static str,
    colour: u32,
    topic: SpellTopic,
) -> SchoolFilter {
    filter(label, piece, colour, Passes::Topic(topic))
}

/// The orbs' colours: bare metal for the weapons' damage types, bronze for what is no element.
const STEEL: u32 = 0xFFB4_BAC4;
const BRONZE: u32 = 0xFFC0_9058;
const NETHER: u32 = 0xFFA0_58E0;

const AIMS: [SchoolFilter; 2] = [
    filter("Self", "icon.filter-self", BRONZE, Passes::Self_),
    filter("Other", "icon.filter-other", BRONZE, Passes::Other),
];

/// The seven elements, then what has none: Life's filters, and War's without the last.
const ELEMENTS_AND_NONE: [SchoolFilter; 8] = [
    topic(
        "Slashing",
        "icon.filter-slashing",
        STEEL,
        SpellTopic::Slashing,
    ),
    topic(
        "Piercing",
        "icon.filter-piercing",
        STEEL,
        SpellTopic::Piercing,
    ),
    topic(
        "Bludgeoning",
        "icon.filter-bludgeoning",
        STEEL,
        SpellTopic::Bludgeoning,
    ),
    topic("Fire", "icon.filter-fire", 0xFFFF_7A1E, SpellTopic::Fire),
    topic("Cold", "icon.filter-cold", 0xFF5C_CCFF, SpellTopic::Cold),
    topic("Acid", "icon.filter-acid", 0xFF7C_D62E, SpellTopic::Acid),
    topic(
        "Lightning",
        "icon.filter-lightning",
        0xFFF0_D040,
        SpellTopic::Lightning,
    ),
    topic(
        "No Element",
        "icon.filter-no-element",
        0xFFF0_6080,
        SpellTopic::NoElement,
    ),
];

/// A school's own filters, in groups.
fn school_filters(school: u32) -> &'static [&'static [SchoolFilter]] {
    const KINDS: [SchoolFilter; 2] = [
        topic(
            "Attributes",
            "icon.filter-attributes",
            BRONZE,
            SpellTopic::Attribute,
        ),
        topic("Skills", "icon.filter-skills", BRONZE, SpellTopic::Skill),
    ];
    const ITEMS: [SchoolFilter; 4] = [
        topic("Weapons", "icon.filter-weapons", BRONZE, SpellTopic::Weapon),
        topic("Armor", "icon.filter-armor", BRONZE, SpellTopic::Armor),
        topic("Portals", "icon.filter-portals", BRONZE, SpellTopic::Portal),
        topic("Locks", "icon.filter-locks", BRONZE, SpellTopic::Lock),
    ];
    const VOID: [SchoolFilter; 3] = [
        topic(
            "Nether Damage",
            "icon.filter-nether",
            NETHER,
            SpellTopic::NetherDamage,
        ),
        topic(
            "Damage Over Time",
            "icon.filter-over-time",
            NETHER,
            SpellTopic::DamageOverTime,
        ),
        topic(
            "Weakening",
            "icon.filter-weakening",
            NETHER,
            SpellTopic::Weakening,
        ),
    ];
    const WAR: &[&[SchoolFilter]] = &[ELEMENTS_AND_NONE.split_at(7).0];
    match school {
        1 => WAR,
        2 => &[&AIMS, &ELEMENTS_AND_NONE],
        3 => &[&ITEMS],
        4 => &[&AIMS, &KINDS],
        5 => &[&VOID],
        _ => &[],
    }
}

/// Each group of `school`'s filters, every filter with its bit in the switches.
fn filter_groups(school: u32) -> impl Iterator<Item = Vec<(u16, &'static SchoolFilter)>> {
    let mut bit = 1;
    school_filters(school).iter().map(move |group| {
        let bits = std::iter::successors(Some(bit), |b| Some(b << 1));
        bit <<= group.len();
        bits.zip(*group).collect()
    })
}

/// The bits of all of `school`'s filters.
fn school_bits(school: u32) -> u16 {
    filter_groups(school)
        .flatten()
        .fold(0, |m, (bit, _)| m | bit)
}

/// Whether `s` shows with its school's filters `off`: a filter hides its spells, and one that two
/// of a group let through goes with the last of them.
fn passes_switches(s: &crate::ui::game::Spell, school: u32, off: u16) -> bool {
    filter_groups(school).all(|group| {
        let of = group
            .iter()
            .filter(|(_, f)| f.passes.lets(s))
            .fold(0, |m, (bit, _)| m | bit);
        of == 0 || of & !off != 0
    })
}

/// The row of filters in the Spellbook's `body`, at scale `k`: under the search box.
#[must_use]
pub fn spell_level_row(body: Rect, k: f32) -> Rect {
    Rect::new(
        body.x,
        body.y + (LIST_TOP - 2.0) * k,
        body.w,
        (LEVEL_ICON + 2.0) * k,
    )
}

/// The spell list in the Spellbook's `body`, at scale `k`: under the row of level filters.
#[must_use]
pub fn spell_list_rect(body: Rect, k: f32) -> Rect {
    let top = LIST_TOP + LEVELS_H;
    Rect::new(
        body.x,
        body.y + top * k,
        body.w * LIST_SHARE,
        body.h - (top + LIST_FOOT) * k,
    )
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
        "{name} is on spell bar {}. Switch to magic mode to see it.",
        tab + 1
    )
}

/// Whether a spell matches the search `needle`: every word of the needle must be a level the
/// spell is (`viii`, `8`), or begin a word of its name or its school, ignoring case. A level
/// word that also begins a name ("i", "v") finds either. An empty needle matches every spell.
#[must_use]
pub fn search_matches(name: &str, level: u32, school: &str, needle: &str) -> bool {
    if needle.trim().is_empty() {
        return true;
    }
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
        self.dailies.forget();
        self.forget_shop_bag();
    }

    /// A spell learned (from a scroll or by spell research) opens the Spellbook on its school's
    /// tab with it chosen, its search cleared so it shows, unless the player turned that off.
    pub(super) fn follow_learned_spells(&mut self, ctx: &Ctx<'_>, state: &GameState) {
        if !state.in_world || state.spells.is_empty() {
            if !state.in_world {
                self.known_spells = None;
            }
            return;
        }
        let ids = state.spells.iter().map(|s| s.id);
        if let Some(known) = &self.known_spells {
            if ids.clone().eq(known.iter().copied()) {
                return;
            }
            let known: std::collections::BTreeSet<u32> = known.iter().copied().collect();
            let learned: Vec<&crate::ui::game::Spell> = state
                .spells
                .iter()
                .filter(|s| !known.contains(&s.id))
                .collect();
            if let Some(spell) = learned
                .last()
                .filter(|_| self.learned_spell_opens && learned.len() <= LEARNED_AT_ONCE)
            {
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
        self.known_spells = Some(ids.collect());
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
            self.leave_components(ctx, state, out);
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
        let off = self.spell_filters.off(school_tab);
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
            .filter(|s| level_bit(s.level) & !off.levels != 0)
            .filter(|s| passes_switches(s, school, off.own))
            .filter(|s| search_matches(&s.name, s.level, school_name, &needle))
            .collect();
        spells.sort_by(|a, b| a.level.cmp(&b.level).then(a.name.cmp(&b.name)));
        let name = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        // The filters under the search box.
        self.draw_spell_filters(p, ctx, state, school_tab, spell_level_row(body, k));
        let area = spell_list_rect(body, k);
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
            // A name cut short is given whole under the pointer, and a recall says where it leads.
            let leads = self.spell_lines.line(s.id);
            if (shown != s.name || leads.is_some()) && ctx.over(&visible) {
                let lines = leads.map(str::to_owned).into_iter().collect();
                self.tip = Some((s.name.clone(), lines));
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
        let r = Rect::new(x, pane.y + top, w, buttons_y - pane.y - top);
        let mut words = self.spell_pane;
        self.spell_details(p, ctx, state, (id, d), (r, &mut words), &[]);
        self.spell_pane = words;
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
    /// its school, mana, duration, range and where a recall leads, then `extra` lines, a red line when its school is
    /// untrained, its description, and the
    /// components it burns in a row of their icons at the foot of `r`. The words between the name
    /// and the components scroll in `pane`.
    pub(super) fn spell_details(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (id, d): (u32, &pyreal_client_contract::view::SpellExamineView),
        (r, pane): (Rect, &mut super::reading_pane::ReadingPane),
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
        let foot = r.bottom();
        let area = Rect::new(x, y, w, foot - 60.0 * k - y);
        let inner = pane.begin(p, ctx, area, id);
        y = inner.y;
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
        if let Some(leads) = self.spell_lines.line(id) {
            lines.extend(p.wrap(&dim, leads, inner.w));
        }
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
        for l in p.wrap(&name, &d.description, inner.w) {
            p.text(&name, x, y, &l);
            y += lh;
        }
        pane.end(p, inner, y);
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

    /// The open school tab's filters, a lit or dimmed icon each, a line between the groups: a level
    /// for each the world has, its numeral on the background the game gives that level's spell
    /// icons, then the school's own. A click switches one on this tab. All, at the right end, is
    /// ticked while every one on the tab is on, and switches them all on or off.
    fn draw_spell_filters(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        tab: usize,
        r: Rect,
    ) {
        use pyreal_client_contract::spellbook::level_mask;
        let k = p.scale;
        let era = state.world_services.era_ui;
        let mut off = self.spell_filters.off(tab);
        let levels: Vec<(u32, &str)> = (1..)
            .zip(LEVELS)
            .filter(|(level, _)| !state.in_world || era.spell_filter(level_mask(*level)))
            .collect();
        let school = SCHOOLS[tab].1;
        let groups: Vec<_> = filter_groups(school).collect();
        let sizes: Vec<usize> = std::iter::once(levels.len())
            .chain(groups.iter().map(Vec::len))
            .collect();
        let rects = spell_filter_rects(r, k, &sizes);
        for pair in rects.windows(2) {
            if let (Some(a), Some(b)) = (pair[0].last(), pair[1].first()) {
                let wide = k.round().max(1.0);
                let x = ((a.right() + b.x - wide) / 2.0).round();
                p.fill(Rect::new(x, a.y, wide, a.h), super::tracker::RULE);
            }
        }
        let (level_rects, school_rects) = rects.split_at(1);
        for (&icon, &(level, label)) in level_rects[0].iter().zip(&levels) {
            let bit = level_bit(level);
            if level_icon(p, ctx, icon, level, label, off.levels & bit == 0) {
                off.levels ^= bit;
            }
            if ctx.input.hover(&icon) {
                self.tip = Some((format!("Level {label}"), Vec::new()));
            }
        }
        for (&icon, (bit, f)) in school_rects.iter().flatten().zip(groups.iter().flatten()) {
            let on = off.own & bit == 0;
            let orb = p.art.ac_spell_orb(f.colour);
            if orb_switch(p, ctx, icon, orb.as_ref(), (f.piece, &f.label[..1]), on) {
                off.own ^= bit;
            }
            if ctx.input.hover(&icon) {
                self.tip = Some((f.label.into(), Vec::new()));
            }
        }
        // All, its box and label alike.
        let all_on = off == Off::default();
        let all = spell_all_filter_rect(r, k);
        let box_w = 20.0 * k;
        let boxed = kit::checkbox(p, ctx, Rect::new(all.x, all.y, box_w, all.h), all_on);
        let from = 24.0 * k;
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let words = Rect::new(all.x + from, all.y, all.w - from, all.h);
        p.text_in(&dim, words, Align::Left, "All");
        let label = Rect::new(
            all.x + box_w + 2.0 * k,
            all.y,
            all.w - box_w - 2.0 * k,
            all.h,
        );
        let labelled = ctx.over_quiet(&label) && ctx.input.clicked(&label);
        if boxed.is_some() || labelled {
            off = if all_on {
                Off {
                    levels: levels.iter().fold(0, |m, (level, _)| m | level_bit(*level)),
                    own: school_bits(school),
                }
            } else {
                Off::default()
            };
        }
        self.spell_filters.set(tab, off);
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
            || self.death_recap.asked.is_some()
            || self.options_page.layout_reset_asked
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
        self.dreamweave_question(p, ctx, state, out);
        self.set_delete_question(p, ctx);
        self.deaths_question(p, ctx);
        self.layout_question(p, ctx);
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
