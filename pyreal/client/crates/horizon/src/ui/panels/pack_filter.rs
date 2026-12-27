//! The inventory's filter: rules on what items are (their kind, value, armor level, spells),
//! all of which or any of which an item must pass. Items that fail are dimmed as a search dims
//! them, and items the filter cannot judge until they are assessed wear a question mark. The rules
//! are kept per world and character in a small text file beside the marks.

use std::path::{Path, PathBuf};

use pyreal_client_contract::UiRequest;

use super::marks::Mark;
use super::{pack_search, WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::appraisals::{self, Appraised, StatKind};
use crate::ui::game::{GameState, Item};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The world policy's key for this feature.
pub const FEATURE: &str = "pack_filters";

/// The most rules a filter holds.
pub const MOST_RULES: usize = 8;

/// The gap between the filter's own requests to assess an item, in seconds.
const ASSESS_GAP: f64 = 0.25;

/// The typing focus of rule `i`'s value is this plus `i`.
const VALUE_FIELD: u32 = 140;

/// What a rule looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attr {
    Kind,
    Value,
    StackSize,
    Mark,
    Stat(StatKind),
    Imbued,
    Tinkered,
    Attuned,
    Rare,
    /// Words anywhere in what assessing the item says: its spells, set, requirements.
    Details,
    /// On DreamWeave, a mod by its name, with a number after it for its least roll.
    Mod,
}

/// Every attribute, in the order the list offers them.
pub const ATTRS: &[Attr] = &[
    Attr::Kind,
    Attr::Value,
    Attr::StackSize,
    Attr::Mark,
    Attr::Stat(StatKind::ArmorLevel),
    Attr::Stat(StatKind::Damage),
    Attr::Stat(StatKind::Speed),
    Attr::Stat(StatKind::AttackSkill),
    Attr::Stat(StatKind::MeleeDefense),
    Attr::Stat(StatKind::MissileDefense),
    Attr::Stat(StatKind::MagicDefense),
    Attr::Stat(StatKind::ManaConversion),
    Attr::Stat(StatKind::ElementalDamageBonus),
    Attr::Stat(StatKind::Workmanship),
    Attr::Stat(StatKind::Burden),
    Attr::Imbued,
    Attr::Tinkered,
    Attr::Attuned,
    Attr::Rare,
    Attr::Details,
    Attr::Mod,
];

/// The attributes the list offers: [`Attr::Mod`], the last, only with DreamWeave's `mods`.
fn offered(mods: bool) -> &'static [Attr] {
    if mods {
        ATTRS
    } else {
        &ATTRS[..ATTRS.len() - 1]
    }
}

impl Attr {
    /// Its name in the list.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kind => "Kind",
            Self::Value => "Value",
            Self::StackSize => "Stack Size",
            Self::Mark => "Mark",
            Self::Stat(StatKind::AttackSkill) => "Attack Bonus",
            Self::Stat(StatKind::ElementalDamageBonus) => "Elemental Bonus",
            Self::Stat(s) => s.name(),
            Self::Imbued => "Imbued",
            Self::Tinkered => "Tinkered",
            Self::Attuned => "Attuned",
            Self::Rare => "Rare",
            Self::Details => "Details",
            Self::Mod => "Mod",
        }
    }

    /// Whether the item must be assessed before the rule can judge it.
    #[must_use]
    pub const fn assessed(self) -> bool {
        !matches!(
            self,
            Self::Kind | Self::Value | Self::StackSize | Self::Mark
        )
    }

    /// The tests the rule can make.
    #[must_use]
    pub const fn tests(self) -> &'static [Test] {
        match self {
            Self::Kind | Self::Mark => &[Test::Is, Test::IsNot],
            Self::Value | Self::StackSize | Self::Stat(_) => &[Test::AtLeast, Test::AtMost],
            Self::Imbued | Self::Tinkered | Self::Attuned | Self::Rare => &[Test::Yes, Test::No],
            Self::Details | Self::Mod => &[Test::Has, Test::HasNot],
        }
    }

    fn key(self) -> String {
        self.name().to_lowercase().replace(' ', "_")
    }

    fn from_key(key: &str) -> Option<Self> {
        ATTRS.iter().copied().find(|a| a.key() == key)
    }
}

/// What a rule asks of its attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Test {
    AtLeast,
    AtMost,
    Is,
    IsNot,
    Has,
    HasNot,
    Yes,
    No,
}

impl Test {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AtLeast => "at least",
            Self::AtMost => "at most",
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::Has => "has",
            Self::HasNot => "has not",
            Self::Yes => "yes",
            Self::No => "no",
        }
    }

    /// Whether the test takes a typed value.
    #[must_use]
    pub const fn takes_value(self) -> bool {
        !matches!(self, Self::Yes | Self::No)
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            Self::AtLeast,
            Self::AtMost,
            Self::Is,
            Self::IsNot,
            Self::Has,
            Self::HasNot,
            Self::Yes,
            Self::No,
        ]
        .into_iter()
        .find(|t| t.name() == name)
    }
}

/// One rule: an attribute, a test and the value typed for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub attr: Attr,
    pub test: Test,
    pub value: String,
}

impl Rule {
    #[must_use]
    pub fn new(attr: Attr) -> Self {
        Self {
            attr,
            test: attr.tests()[0],
            value: String::new(),
        }
    }
}

/// What a filter makes of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    /// A rule needs the item assessed first.
    Unknown,
}

/// The rules and how they join, and where they are kept.
#[derive(Debug, Default)]
pub struct Filter {
    pub rules: Vec<Rule>,
    /// An item must pass any one rule, not every rule.
    pub any: bool,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
}

impl Filter {
    /// Whether any rule is set.
    #[must_use]
    pub fn on(&self) -> bool {
        !self.rules.is_empty()
    }

    /// What the rules make of `item`, marked `mark`, assessed as `known` says.
    #[must_use]
    pub fn judge(&self, item: &Item, mark: Option<Mark>, known: Option<&Appraised>) -> Verdict {
        let verdicts = self
            .rules
            .iter()
            .map(|r| rule_verdict(r, item, mark, known));
        let (mut pass, mut fail, mut unknown) = (false, false, false);
        for v in verdicts {
            match v {
                Verdict::Pass => pass = true,
                Verdict::Fail => fail = true,
                Verdict::Unknown => unknown = true,
            }
        }
        if self.rules.is_empty() {
            Verdict::Pass
        } else if self.any {
            if pass {
                Verdict::Pass
            } else if unknown {
                Verdict::Unknown
            } else {
                Verdict::Fail
            }
        } else if fail {
            Verdict::Fail
        } else if unknown {
            Verdict::Unknown
        } else {
            Verdict::Pass
        }
    }

    /// The rules for character `name` on the world at `address`, read from `dir` once per
    /// character.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.path = dir.map(|d| d.join(file_name(address, name)));
        let text = self
            .path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        (self.any, self.rules) = parse(&text);
        self.loaded_for = Some(key);
    }

    /// Keep the rules in the character's file.
    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, to_text(self.any, &self.rules)));
        if let Err(e) = written {
            tracing::warn!("the pack filter was not kept: {e}");
        }
    }
}

/// The file a character's filter is kept in, beside its marks.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    super::marks::file_name(address, name).replacen("horizon-marks-", "horizon-filter-", 1)
}

/// The rules as the file keeps them: `any` or `all`, then a rule a line, tab between its parts.
#[must_use]
pub fn to_text(any: bool, rules: &[Rule]) -> String {
    let mut text = String::from(if any { "any\n" } else { "all\n" });
    for r in rules {
        text.push_str(&format!(
            "{}\t{}\t{}\n",
            r.attr.key(),
            r.test.name(),
            r.value.trim()
        ));
    }
    text
}

/// The rules in a file's text; a line it cannot read is passed over.
#[must_use]
pub fn parse(text: &str) -> (bool, Vec<Rule>) {
    let mut lines = text.lines();
    let any = lines.next().is_some_and(|l| l.trim() == "any");
    let rules = lines
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let attr = Attr::from_key(parts.next()?.trim())?;
            let test =
                Test::from_name(parts.next()?.trim()).filter(|t| attr.tests().contains(t))?;
            let value = parts.next().unwrap_or("").trim().to_owned();
            Some(Rule { attr, test, value })
        })
        .take(MOST_RULES)
        .collect();
    (any, rules)
}

/// The mark a Mark rule's typed word names, as the rule matches it.
fn typed_mark(value: &str) -> Option<Mark> {
    let typed = value.trim().to_lowercase();
    [Mark::Keep, Mark::Junk]
        .into_iter()
        .find(|m| !typed.is_empty() && m.word().starts_with(typed.as_str()))
}

/// What one rule makes of an item.
fn rule_verdict(
    rule: &Rule,
    item: &Item,
    mark: Option<Mark>,
    known: Option<&Appraised>,
) -> Verdict {
    let typed = rule.value.trim().to_lowercase();
    let number = typed.replace(',', "").parse::<f64>().ok();
    let measure = |v: f64| match (rule.test, number) {
        (Test::AtLeast, Some(n)) => v >= n,
        (Test::AtMost, Some(n)) => v <= n,
        // A number not yet typed holds nothing back.
        _ => true,
    };
    let yes_no = |v: bool| if rule.test == Test::No { !v } else { v };
    let pass = |b: bool| if b { Verdict::Pass } else { Verdict::Fail };
    let assessed = known.is_some() || item.safety.appraised;
    if rule.attr.assessed() && !assessed {
        return Verdict::Unknown;
    }
    match rule.attr {
        Attr::Kind => {
            let obj_type = item.decoration.as_ref().map_or(0, |d| d.obj_type);
            let is = typed.is_empty() || pack_search::names_kind(&typed, obj_type);
            pass(if rule.test == Test::IsNot { !is } else { is })
        }
        Attr::Mark => {
            let word = mark.map_or("none", Mark::word);
            let is = typed.is_empty() || word.starts_with(typed.as_str());
            pass(if rule.test == Test::IsNot { !is } else { is })
        }
        #[allow(clippy::cast_precision_loss)]
        Attr::Value => pass(measure(item.safety.value.map_or(0.0, f64::from))),
        Attr::StackSize => pass(measure(f64::from(item.stack.unwrap_or(1)))),
        Attr::Stat(kind) => {
            let Some(k) = known else {
                return Verdict::Unknown;
            };
            // A number the item does not have counts as nothing.
            let v = k
                .stats
                .iter()
                .find(|s| s.kind == kind)
                .map_or(0.0, |s| s.with_spells.unwrap_or(s.value));
            pass(measure(v))
        }
        Attr::Imbued => pass(yes_no(item.safety.imbued)),
        Attr::Tinkered => pass(yes_no(item.safety.tinkered)),
        Attr::Attuned => pass(yes_no(item.attuned || item.safety.attuned)),
        Attr::Rare => pass(yes_no(item.safety.rare)),
        Attr::Details => {
            let Some(k) = known else {
                return Verdict::Unknown;
            };
            let d = &k.detail;
            let has = typed.is_empty()
                || d.runs
                    .iter()
                    .map(|(t, _, _)| t.as_str())
                    .chain(d.rows.iter().flat_map(|(a, b, _)| [a.as_str(), b.as_str()]))
                    .chain(d.misc.iter().flat_map(|(a, b, _)| [a.as_str(), b.as_str()]))
                    .chain(std::iter::once(d.level.as_str()))
                    .any(|t| t.to_lowercase().contains(typed.as_str()));
            pass(if rule.test == Test::HasNot { !has } else { has })
        }
        Attr::Mod => {
            let Some(k) = known else {
                return Verdict::Unknown;
            };
            let has = typed.is_empty() || pyreal_presentation::item_mods::named(&k.mods, &typed);
            pass(if rule.test == Test::HasNot { !has } else { has })
        }
    }
}

/// Which list of the filter's panel is open: rule `i`'s attributes or its tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterList {
    Attr(usize),
    Test(usize),
}

/// What the Filter button's tooltip says, with `rules` rules on and the panel `open` or not.
#[must_use]
pub fn filter_tip(rules: usize, open: bool) -> Vec<String> {
    let b = crate::ui::kit::TOOLTIP_BULLET;
    let mut lines = vec![if open {
        "Closes the Filter Items panel.".to_owned()
    } else {
        "Opens the Filter Items panel.".to_owned()
    }];
    lines.push(format!(
        "{b}Its rules pick items by what they are, such as an armor level or a spell."
    ));
    lines.push(format!(
        "{b}Items that do not pass are dimmed, as a search dims them."
    ));
    lines.push(format!(
        "{b}The button is lit while the panel is open or rules are on."
    ));
    lines.push(match rules {
        0 => "No rules are on.".to_owned(),
        1 => "1 rule is on.".to_owned(),
        n => format!("{n} rules are on."),
    });
    lines
}

impl Windows {
    /// Whether the filter judges items now: rules are set and the world allows it.
    #[must_use]
    pub fn filtering(&self, state: &GameState) -> bool {
        self.pack_filter.on() && state.allows_feature(FEATURE)
    }

    /// What the filter makes of `item`: [`Verdict::Pass`] while it is not filtering.
    #[must_use]
    pub fn filter_verdict(&self, state: &GameState, item: &Item) -> Verdict {
        if !self.filtering(state) {
            return Verdict::Pass;
        }
        self.pack_filter.judge(
            item,
            self.marks.get(item),
            appraisals::known(state, item.id),
        )
    }

    /// The carried items in the packs the filter cannot judge until they are assessed.
    fn unassessed<'s>(&self, state: &'s GameState) -> Vec<&'s Item> {
        state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
            .filter(|i| self.filter_verdict(state, i) == Verdict::Unknown)
            .collect()
    }

    /// While the player has asked, assess the items the filter cannot judge, one every
    /// [`ASSESS_GAP`].
    pub(super) fn follow_filter_assess(&mut self, state: &GameState, now: f64, out: &mut Outcome) {
        // The answers a rule reads come to the interface only for the items it watches.
        let reads_answers = self
            .pack_filter
            .rules
            .iter()
            .any(|r| matches!(r.attr, Attr::Stat(_) | Attr::Details | Attr::Mod));
        if reads_answers && self.filtering(state) {
            out.watch_appraisals.extend(
                state
                    .pack
                    .iter()
                    .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
                    .map(|i| i.id),
            );
        }
        if !self.filter_assessing || now - self.filter_asked_at < ASSESS_GAP {
            return;
        }
        let waiting: Vec<Item> = self.unassessed(state).into_iter().cloned().collect();
        if waiting.is_empty() {
            self.filter_assessing = false;
            return;
        }
        let book = &mut self.appraisals;
        if let Some(i) = waiting
            .iter()
            .find(|i| book.want(i, appraisals::known(state, i.id), now))
        {
            self.filter_asked_at = now;
            out.requests.push(UiRequest::Appraise(i.id));
        }
    }

    /// The Filter button right of the search box, a funnel lit while rules are on: it opens and
    /// closes Filter Items, the first time beside the inventory, and its tooltip says how many
    /// rules are on. A world that turns the filter off greys it, with its note.
    pub(super) fn filter_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        r: Rect,
    ) {
        let allowed = state.allows_feature(FEATURE);
        let n = self.pack_filter.rules.len();
        let open = self.is_open(WindowId::FilterItems);
        let lit = allowed && (open || n > 0);
        if kit::button_lit(p, ctx, r, "", allowed, lit) {
            if open {
                self.close(WindowId::FilterItems);
            } else {
                self.place_filter_items(p);
                self.open(WindowId::FilterItems, ctx.time);
            }
            self.filter_list = None;
        }
        kit::glyph_label(p, ctx, r, crate::ui::hud::glyphs::FUNNEL, "", allowed, lit);
        if ctx.input.hover(&r) {
            let lines = state
                .feature_refusal(FEATURE)
                .map_or_else(|| filter_tip(n, open), |why| vec![why]);
            self.tip = Some(("Filter".into(), lines));
        }
        if !allowed {
            self.close(WindowId::FilterItems);
        }
    }

    /// The first time Filter Items opens, it stands beside the inventory where the screen has
    /// room, its top level with the inventory's.
    fn place_filter_items(&mut self, p: &Painter<'_>) {
        let k = p.scale;
        let Some((_, inv)) = self
            .rects(k)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
        else {
            return;
        };
        let s = self.states.entry(WindowId::FilterItems).or_default();
        if s.pos.is_some() {
            return;
        }
        let w = WindowId::FilterItems.geometry().0 .0 * k;
        let x = if inv.right() + 8.0 * k + w <= p.screen.0 {
            inv.right() + 8.0 * k
        } else {
            (inv.x - 8.0 * k - w).max(0.0)
        };
        s.pos = Some((x, inv.y));
    }

    /// The Filter Items window's body `panel`: a row a rule in a list that scrolls, then Add
    /// Rule, Match all or Match any, Assess and Clear.
    pub(super) fn filter_items_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        panel: Rect,
    ) {
        if !state.allows_feature(FEATURE) {
            self.close(WindowId::FilterItems);
            return;
        }
        let k = p.scale;
        let row_h = 32.0 * k;
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let attrs = offered(self.dreamweave_shown(state));
        // The rules, scrolling where there are more than fit.
        let area = Rect::new(
            panel.x,
            panel.y + 4.0 * k,
            panel.w,
            panel.bottom() - 104.0 * k - (panel.y + 4.0 * k),
        );
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * self.pack_filter.rules.len() as f32 + 6.0 * k;
        // Rule `i`'s two list boxes with the rules scrolled to `offset`: what it reads and how it
        // tests it.
        let boxes_at = |offset: f32, i: usize| {
            #[allow(clippy::cast_precision_loss)]
            let y = area.y + 4.0 * k - offset + i as f32 * row_h;
            let attr_r = Rect::new(panel.x + 12.0 * k, y, 170.0 * k, 26.0 * k);
            (
                attr_r,
                Rect::new(attr_r.right() + 6.0 * k, y, 104.0 * k, 26.0 * k),
            )
        };
        let shown = |y: f32| y + 26.0 * k >= area.y && y <= area.bottom();
        // The open list, where it was drawn last frame, takes the presses and the wheel over it
        // before the rules scroll or draw; a press off it only closes it. A list scrolled out of
        // sight is closed below, so it covers nothing.
        let occluders = ctx.input.occluders.len();
        if let Some((anchor, count)) = self.filter_list.and_then(|l| {
            let (FilterList::Attr(i) | FilterList::Test(i)) = l;
            let rule = self.pack_filter.rules.get(i)?;
            let (attr_r, test_r) = boxes_at(self.filter_scroll, i);
            shown(attr_r.y).then(|| match l {
                FilterList::Attr(_) => (attr_r, attrs.len()),
                FilterList::Test(_) => (test_r, rule.attr.tests().len()),
            })
        }) {
            if kit::dropdown_dismissed(p, ctx, anchor, count) {
                self.filter_list = None;
            } else {
                ctx.input
                    .occluders
                    .push(kit::dropdown_list_rect(p, anchor, count));
            }
        }
        let offset = kit::scroll(p, ctx, area, content, &mut self.filter_scroll);
        p.list.push_clip(area);
        let mut changed = false;
        let mut remove = None;
        let mut lists: Vec<(FilterList, Rect)> = Vec::new();
        let boxes = |i| boxes_at(offset, i);
        for i in 0..self.pack_filter.rules.len() {
            let (attr_r, test_r) = boxes(i);
            let y = attr_r.y;
            let rule = self.pack_filter.rules[i].clone();
            let value_r = Rect::new(test_r.right() + 6.0 * k, y, 96.0 * k, 26.0 * k);
            let gone_r = Rect::new(panel.right() - 50.0 * k, y, 26.0 * k, 26.0 * k);
            if !shown(y) {
                ctx.input
                    .nav
                    .note_hidden(Rect::new(attr_r.x, y, 420.0 * k, 26.0 * k));
                if matches!(self.filter_list, Some(FilterList::Attr(j) | FilterList::Test(j)) if j == i)
                {
                    self.filter_list = None;
                }
                continue;
            }
            let attr_name = if rule.attr.assessed() {
                format!("{} *", rule.attr.name())
            } else {
                rule.attr.name().to_owned()
            };
            let open = self.filter_list;
            if kit::dropdown_box(
                p,
                ctx,
                attr_r,
                &attr_name,
                open == Some(FilterList::Attr(i)),
                true,
            ) {
                self.filter_list =
                    (open != Some(FilterList::Attr(i))).then_some(FilterList::Attr(i));
            }
            if kit::dropdown_box(
                p,
                ctx,
                test_r,
                rule.test.name(),
                open == Some(FilterList::Test(i)),
                true,
            ) {
                self.filter_list =
                    (open != Some(FilterList::Test(i))).then_some(FilterList::Test(i));
            }
            lists.push((FilterList::Attr(i), attr_r));
            lists.push((FilterList::Test(i), test_r));
            if rule.test.takes_value() {
                let mut value = rule.value.clone();
                kit::text_box(
                    p,
                    ctx,
                    value_r,
                    &mut value,
                    &mut self.typing_field,
                    VALUE_FIELD + u32::try_from(i).unwrap_or(0),
                );
                if value != rule.value {
                    self.pack_filter.rules[i].value = value;
                    changed = true;
                }
                if let Some(mark) = (rule.attr == Attr::Mark)
                    .then(|| typed_mark(&rule.value))
                    .flatten()
                {
                    let side = 14.0 * k;
                    let at = Rect::new(
                        value_r.right() - 6.0 * k - side,
                        value_r.y + (value_r.h - side) / 2.0,
                        side,
                        side,
                    );
                    super::items::mark_glyph(p, at, mark);
                }
            }
            if kit::button(p, ctx, gone_r, "x", true) {
                remove = Some(i);
            }
        }
        p.list.pop_clip();
        let y = panel.bottom() - 98.0 * k;
        let full = self.pack_filter.rules.len() >= MOST_RULES;
        if kit::button(
            p,
            ctx,
            Rect::new(panel.x + 12.0 * k, y, 110.0 * k, 28.0 * k),
            "Add Rule",
            !full,
        ) {
            self.pack_filter
                .rules
                .push(Rule::new(Attr::Stat(StatKind::ArmorLevel)));
            changed = true;
        }
        let at = Some(usize::from(self.pack_filter.any));
        if let Some(c) = kit::radios(
            p,
            ctx,
            Rect::new(panel.x + 136.0 * k, y + 2.0 * k, 290.0 * k, 24.0 * k),
            &["Match all", "Match any"],
            at,
        ) {
            self.pack_filter.any = c == 1;
            changed = true;
        }
        let waiting = self.unassessed(state).len();
        let note = if waiting == 1 {
            "1 item is not assessed yet, so the filter cannot check it.".to_owned()
        } else if waiting > 1 {
            format!("{waiting} items are not assessed yet, so the filter cannot check them.")
        } else {
            "Items that do not match are dimmed, as in a search.".to_owned()
        };
        p.text(&small, panel.x + 12.0 * k, y + 42.0 * k, &note);
        let assess_label = if self.filter_assessing {
            "Stop".to_owned()
        } else {
            format!("Assess {waiting}")
        };
        if kit::button(
            p,
            ctx,
            Rect::new(panel.x + 12.0 * k, y + 66.0 * k, 110.0 * k, 28.0 * k),
            &assess_label,
            waiting > 0 || self.filter_assessing,
        ) {
            self.filter_assessing = !self.filter_assessing;
        }
        if kit::button(
            p,
            ctx,
            Rect::new(panel.x + 130.0 * k, y + 66.0 * k, 100.0 * k, 28.0 * k),
            "Clear",
            self.pack_filter.on(),
        ) {
            self.pack_filter.rules.clear();
            self.filter_list = None;
            changed = true;
        }
        if let Some(i) = remove {
            self.pack_filter.rules.remove(i);
            self.filter_list = None;
            changed = true;
        }
        ctx.input.occluders.truncate(occluders);
        // The open list, over the rows below it.
        if let Some((list, anchor)) = lists
            .iter()
            .find(|(l, _)| Some(*l) == self.filter_list)
            .copied()
        {
            let i = match list {
                FilterList::Attr(i) | FilterList::Test(i) => i,
            };
            if let Some(rule) = self.pack_filter.rules.get(i).cloned() {
                let names: Vec<String> = match list {
                    FilterList::Attr(_) => attrs
                        .iter()
                        .map(|a| {
                            if a.assessed() {
                                format!("{} *", a.name())
                            } else {
                                a.name().to_owned()
                            }
                        })
                        .collect(),
                    FilterList::Test(_) => rule
                        .attr
                        .tests()
                        .iter()
                        .map(|t| t.name().to_owned())
                        .collect(),
                };
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let at = match list {
                    FilterList::Attr(_) => attrs.iter().position(|a| *a == rule.attr).unwrap_or(0),
                    FilterList::Test(_) => rule
                        .attr
                        .tests()
                        .iter()
                        .position(|t| *t == rule.test)
                        .unwrap_or(0),
                };
                if let Some(c) =
                    kit::dropdown_list(p, ctx, anchor, &refs, at, &mut self.filter_list_top)
                {
                    let r = &mut self.pack_filter.rules[i];
                    match list {
                        FilterList::Attr(_) => {
                            if attrs[c] != r.attr {
                                *r = Rule::new(attrs[c]);
                            }
                        }
                        FilterList::Test(_) => r.test = r.attr.tests()[c],
                    }
                    self.filter_list = None;
                    changed = true;
                } else if kit::dropdown_dismissed(p, ctx, anchor, refs.len()) {
                    self.filter_list = None;
                }
            }
        }
        if changed {
            self.pack_filter.save();
        }
    }

    /// The inventory foot's words while the filter is on: how many items pass, and how many it
    /// cannot judge yet.
    pub(super) fn filter_foot(&self, state: &GameState) -> Option<String> {
        if !self.filtering(state) {
            return None;
        }
        let (mut pass, mut unknown) = (0, 0);
        for it in state
            .pack
            .iter()
            .chain(state.side_packs.iter().flat_map(|(_, items)| items.iter()))
            .filter(|i| pack_search::matches(i, self.marks.get(i), &self.pack_search))
        {
            match self.filter_verdict(state, it) {
                Verdict::Pass => pass += 1,
                Verdict::Unknown => unknown += 1,
                Verdict::Fail => {}
            }
        }
        Some(if unknown > 0 {
            format!("{pass} match, {unknown} not assessed")
        } else {
            format!("{pass} match")
        })
    }
}

/// The question mark over an item the filter cannot judge until it is assessed.
pub(super) fn unknown_mark(p: &mut Painter<'_>, r: Rect) {
    let k = p.scale;
    let style = TextStyle::new(Family::Body, 16.0, 0xFFE8_A040).edge(0xFF00_0000);
    p.text_in(
        &style,
        Rect::new(r.right() - 16.0 * k, r.y, 14.0 * k, 20.0 * k),
        Align::Left,
        "?",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::appraisals::Stat;
    use pyreal_client_contract::view::{SellSafety, SlotDecoration};
    use pyreal_rules::weenie::item_type;

    fn helm() -> Item {
        Item {
            name: "Steel Helm".into(),
            decoration: Some(SlotDecoration {
                obj_type: item_type::ARMOR,
                ..SlotDecoration::default()
            }),
            safety: SellSafety {
                value: Some(900),
                ..SellSafety::default()
            },
            ..Item::default()
        }
    }

    fn assessed(armor: f64) -> Appraised {
        Appraised {
            success: true,
            stats: vec![Stat::plain(StatKind::ArmorLevel, armor)],
            ..Appraised::default()
        }
    }

    fn filter(any: bool, rules: &[(Attr, Test, &str)]) -> Filter {
        Filter {
            rules: rules
                .iter()
                .map(|(attr, test, value)| Rule {
                    attr: *attr,
                    test: *test,
                    value: (*value).into(),
                })
                .collect(),
            any,
            ..Filter::default()
        }
    }

    #[test]
    fn a_rule_on_what_an_assess_says_waits_for_the_assess() {
        let f = filter(
            false,
            &[(Attr::Stat(StatKind::ArmorLevel), Test::AtLeast, "300")],
        );
        assert_eq!(f.judge(&helm(), None, None), Verdict::Unknown);
        assert_eq!(
            f.judge(&helm(), None, Some(&assessed(320.0))),
            Verdict::Pass
        );
        assert_eq!(
            f.judge(&helm(), None, Some(&assessed(250.0))),
            Verdict::Fail
        );
    }

    #[test]
    fn a_mod_rule_names_a_dreamweave_mod_and_its_least_roll() {
        let modded = Appraised {
            success: true,
            mods: pyreal_presentation::item_mods::read(
                "Weapon Mods:\n- Heft [70%]: +15.4 damage\n- Precision [88%]: +21.9% critical chance",
            ),
            ..Appraised::default()
        };
        let judge = |test, value: &str, known: Option<&Appraised>| {
            filter(false, &[(Attr::Mod, test, value)]).judge(&helm(), None, known)
        };
        assert_eq!(judge(Test::Has, "precision", None), Verdict::Unknown);
        assert_eq!(judge(Test::Has, "precision", Some(&modded)), Verdict::Pass);
        assert_eq!(
            judge(Test::Has, "Precision 85", Some(&modded)),
            Verdict::Pass
        );
        assert_eq!(
            judge(Test::Has, "precision 90", Some(&modded)),
            Verdict::Fail
        );
        assert_eq!(judge(Test::Has, "deadeye", Some(&modded)), Verdict::Fail);
        assert_eq!(judge(Test::HasNot, "deadeye", Some(&modded)), Verdict::Pass);
        assert_eq!(
            judge(Test::Has, "heft", Some(&assessed(300.0))),
            Verdict::Fail
        );
        // The list offers it last, and only with DreamWeave's interface.
        assert_eq!(offered(true).last(), Some(&Attr::Mod));
        assert!(!offered(false).contains(&Attr::Mod));
        assert_eq!(Attr::from_key("mod"), Some(Attr::Mod));
    }

    #[test]
    fn match_all_narrows_and_match_any_widens() {
        let rules = [
            (Attr::Kind, Test::Is, "armor"),
            (Attr::Value, Test::AtLeast, "1,000"),
        ];
        assert_eq!(
            filter(false, &rules).judge(&helm(), None, None),
            Verdict::Fail
        );
        assert_eq!(
            filter(true, &rules).judge(&helm(), None, None),
            Verdict::Pass
        );
        let marked = [(Attr::Mark, Test::Is, "keep")];
        assert_eq!(
            filter(false, &marked).judge(&helm(), Some(Mark::Keep), None),
            Verdict::Pass
        );
        assert_eq!(
            filter(false, &marked).judge(&helm(), None, None),
            Verdict::Fail
        );
    }

    #[test]
    fn the_rules_are_kept_as_text_and_read_back() {
        let f = filter(
            true,
            &[
                (Attr::Stat(StatKind::MeleeDefense), Test::AtMost, "20"),
                (Attr::Details, Test::Has, "Legendary"),
                (Attr::Imbued, Test::Yes, ""),
            ],
        );
        let text = to_text(f.any, &f.rules);
        assert_eq!(
            text,
            "any\nmelee_defense\tat most\t20\ndetails\thas\tLegendary\nimbued\tyes\t\n"
        );
        assert_eq!(parse(&text), (true, f.rules.clone()));
        // A line it cannot read is passed over.
        assert_eq!(parse("all\nnonsense\tis\tx\n").1, Vec::new());
    }
}
