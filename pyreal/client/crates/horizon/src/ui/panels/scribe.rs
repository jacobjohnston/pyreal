//! The Spellbook's Research tab, on worlds with level VIII spells: the level VIII spells a scroll
//! can be made for, with Search and the Unknown and school filters, and the chosen spell's steps
//! from components to scroll, what to do next, and Research and Read, Research or Read.
//!
//! Horizon only draws: the run controller hands over a [`ScribeView`], and each button goes back
//! as its `/ra scribe` word.

use pyreal_presentation::spell as words;

use super::Windows;
use crate::art::Family;
use crate::draw::{Rect, WHITE};
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// A scroll the run controller lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScribeRow {
    /// The spell's name.
    pub name: String,
    pub count: u32,
    /// The character knows the spell.
    pub known: bool,
    /// What it would be made from.
    pub uses: String,
}

/// A level VIII spell as the Research tab shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScribeSpell {
    /// The recipe's name, as `/ra scribe make` takes it.
    pub name: String,
    pub spell: u32,
    pub spell_name: String,
    /// 1 War, 2 Life, 3 Item, 4 Creature, 5 Void; 0 when the spell table doesn't say.
    pub school: u32,
    /// The spell's icon, power and bitfield, as the spellbook composes its picture; 0 for none.
    pub spell_icon: [u32; 3],
    pub known: bool,
    /// How many scrolls what is carried makes.
    pub make: u32,
    /// The scrolls of it carried.
    pub scrolls: u32,
    /// What one more scroll still needs.
    pub missing: Vec<String>,
    /// The quill, the Mana Scarab, the Infused Quill, the ink, the enchanted quill, the glyph and
    /// the scroll, each by name with how many are carried.
    pub parts: Vec<(String, u32)>,
    /// The pictures of [`Self::parts`], in their order: icon, underlay and overlay (0 for none).
    pub icons: Vec<[u32; 3]>,
}

/// Scroll crafting as the run controller shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScribeView {
    /// What can be made now.
    pub make: Vec<ScribeRow>,
    /// The level VIII scrolls carried.
    pub read: Vec<ScribeRow>,
    /// Unknown spells that can't be made yet, and what each lacks.
    pub missing: Vec<(String, String)>,
    /// The components carried, by kind.
    pub carried: Vec<(String, Vec<(String, u32)>)>,
    pub read_after: bool,
    pub hide_known: bool,
    /// The step running now.
    pub step: Option<String>,
    /// How the last job went.
    pub last: Option<String>,
    /// What Make One of Each would make, while it waits for the answer.
    pub confirm: Option<String>,
    /// The spells the Research tab lists.
    pub spells: Vec<ScribeSpell>,
}

/// Where a spell stands, in the order the list gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    /// A scroll of it is carried and the spell is not known.
    InPack,
    /// Its scroll can be researched now and the spell is not known.
    Ready,
    /// One more scroll needs this many components.
    Needs(usize),
    Known,
}

impl Stands {
    #[must_use]
    pub fn of(s: &ScribeSpell) -> Self {
        if s.known {
            Self::Known
        } else if s.scrolls > 0 {
            Self::InPack
        } else if s.make > 0 {
            Self::Ready
        } else {
            Self::Needs(s.missing.len())
        }
    }

    /// The tag's colour, as the Journal's timers colour Ready and the time left.
    #[must_use]
    pub const fn colour(self) -> Option<u32> {
        match self {
            Self::InPack | Self::Ready => Some(super::notebook::READY_COLOUR),
            Self::Needs(1) => Some(super::notebook::RUNNING_COLOUR),
            Self::Needs(_) => Some(NEEDS_MORE_COLOUR),
            Self::Known => None,
        }
    }

    /// The tag at the end of the spell's row.
    #[must_use]
    pub fn tag(self) -> String {
        match self {
            Self::InPack => "In your pack".to_owned(),
            Self::Ready => "Ready".to_owned(),
            Self::Needs(n) => format!("Needs {n}"),
            Self::Known => "Known".to_owned(),
        }
    }
}

/// The Journal's timer colours, which the tags share.
pub use super::notebook::{READY_COLOUR, RUNNING_COLOUR};

/// The colour of a spell that needs two components or more.
pub const NEEDS_MORE_COLOUR: u32 = 0xFFF0_9A72;

/// The filters over the list: Unknown, then the schools as the game numbers them.
pub const FILTERS: [(&str, u32); 6] = [
    ("Unknown", 0),
    ("Creature", 4),
    ("Item", 3),
    ("Life", 2),
    ("War", 1),
    ("Void", 5),
];

/// What the tab keeps of its own.
#[derive(Debug)]
pub struct ScribePanel {
    /// Part of a spell's name to look for.
    pub find: String,
    /// Only the spells not known are listed.
    pub unknown_only: bool,
    /// The schools switched on, by the game's number as a bit; none on lists them all.
    pub schools: u32,
    /// The chosen spell's recipe name.
    pub chosen: Option<String>,
    scroll: f32,
    /// The chosen spell's recipe.
    pane: super::reading_pane::ReadingPane,
    /// The controls this frame by name, for tests.
    pub controls: Vec<(String, Rect)>,
    /// Every line the tab showed this frame, for tests.
    pub texts: Vec<String>,
}

impl Default for ScribePanel {
    fn default() -> Self {
        Self {
            find: String::new(),
            unknown_only: true,
            schools: 0,
            chosen: None,
            scroll: 0.0,
            pane: super::reading_pane::ReadingPane::default(),
            controls: Vec::new(),
            texts: Vec::new(),
        }
    }
}

pub const TAB_TEXT: &str = "Research";
pub const SEARCH_HINT: &str = "Search";
pub const NOTHING_SHOWN: &str = "No spells shown.";
pub const CHOOSE: &str = "Choose a spell.";
pub const RESEARCH: &str = "Research";
pub const RESEARCH_AND_READ: &str = "Research and Read";
pub const READ: &str = "Read";
pub const STOP: &str = "Stop";
/// Where quills, inks and glyphs come from.
pub const DROPS: &str = "Quills, inks and glyphs drop in Mana Forge and stronghold chests.";
/// Where Mana Scarabs come from.
pub const SCARABS: &str =
    "Gilly in Candeth Keep and the archmages in the strongholds sell Mana Scarabs.";
/// The Component Exchanger.
pub const EXCHANGER: &str =
    "The Component Exchanger at a Mana Forge trades a component and an MMD note for a random one.";
/// The Search box's text-box id.
const FIND_FIELD: u32 = 0x0C4A_7900;

/// The line over the list: how many spells not known can be researched now.
#[must_use]
pub fn ready_line(view: &ScribeView) -> String {
    let n = view
        .spells
        .iter()
        .filter(|s| !s.known && s.make > 0)
        .count();
    match n {
        0 => "You don't have the components to research a spell you don't know.".to_owned(),
        1 => "You have the components to research 1 spell.".to_owned(),
        n => format!("You have the components to research {n} spells."),
    }
}

/// The spells listed under `panel`'s Search and filters, readiest first.
#[must_use]
pub fn listed<'a>(view: &'a ScribeView, panel: &ScribePanel) -> Vec<&'a ScribeSpell> {
    let find = panel.find.trim().to_lowercase();
    let mut out: Vec<&ScribeSpell> = view
        .spells
        .iter()
        .filter(|s| !(panel.unknown_only && s.known))
        .filter(|s| panel.schools == 0 || panel.schools & (1 << s.school) != 0)
        .filter(|s| s.spell_name.to_lowercase().contains(&find))
        .collect();
    out.sort_by(|a, b| {
        Stands::of(a)
            .cmp(&Stands::of(b))
            .then(a.spell_name.cmp(&b.spell_name))
    });
    out
}

/// "a" or "an" before `name`.
fn a(name: &str) -> String {
    let vowel = name
        .chars()
        .next()
        .is_some_and(|c| "AEIOUaeiou".contains(c));
    format!("{} {name}", if vowel { "an" } else { "a" })
}

/// Names joined as a sentence lists them.
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What to do next with `s`, and the buttons that do it.
#[must_use]
pub fn next(s: &ScribeSpell) -> (String, Vec<&'static str>) {
    let scroll = s.parts.get(6).map_or("", |p| p.0.as_str());
    match Stands::of(s) {
        Stands::Known if s.make > 0 => (
            "You know this spell. You have the components to research its scroll.".to_owned(),
            vec![RESEARCH],
        ),
        Stands::Known => ("You know this spell.".to_owned(), Vec::new()),
        Stands::InPack => (format!("Read the {scroll} in your pack."), vec![READ]),
        Stands::Ready => (
            "Research it. You have all of the required components.".to_owned(),
            vec![RESEARCH_AND_READ, RESEARCH],
        ),
        Stands::Needs(_) => (format!("You need {}.", joined(&s.missing)), Vec::new()),
    }
}

/// A step: its title, how it is done, where it stands, and the parts it uses by their place in
/// [`ScribeSpell::parts`].
pub type Step = (String, String, String, Vec<usize>);

/// The steps from components to the spell: each one's title, how it is done and where it stands:
/// Done, Ready (its components are at hand), Needs and the components missing, or After the step
/// before it.
#[must_use]
pub fn steps(s: &ScribeSpell) -> Vec<Step> {
    let part = |i: usize| s.parts.get(i).cloned().unwrap_or_default();
    let (base, scarab, infused, ink, quill, glyph, scroll) = (
        part(0),
        part(1),
        part(2),
        part(3),
        part(4),
        part(5),
        part(6),
    );
    let stands = |n: usize, done: bool, short: Vec<&(String, u32)>, at_hand: bool| {
        let short: Vec<String> = short
            .into_iter()
            .filter(|p| p.1 == 0)
            .map(|p| p.0.clone())
            .collect();
        if done {
            "Done".to_owned()
        } else if !short.is_empty() {
            format!("Needs {}", joined(&short))
        } else if at_hand {
            "Ready".to_owned()
        } else {
            format!("After step {}", n - 1)
        }
    };
    let made = scroll.1 > 0;
    vec![
        (
            "Infuse the quill".to_owned(),
            format!("Use {} on a Mana Scarab.", a(&base.0)),
            stands(
                1,
                infused.1 > 0 || quill.1 > 0 || made,
                vec![&base, &scarab],
                true,
            ),
            vec![0, 1],
        ),
        (
            "Dip it in ink".to_owned(),
            format!("Use the {} on {}.", infused.0, a(&ink.0)),
            stands(2, quill.1 > 0 || made, vec![&ink], infused.1 > 0),
            vec![3],
        ),
        (
            "Make the scroll".to_owned(),
            format!("Use the {} on {}.", quill.0, a(&glyph.0)),
            stands(3, made, vec![&glyph], quill.1 > 0),
            vec![5],
        ),
        (
            "Read it".to_owned(),
            format!("Read the {} to learn the spell.", scroll.0),
            stands(4, s.known, Vec::new(), made),
            vec![6],
        ),
        (
            "Cast it".to_owned(),
            "A cast uses one Mana Scarab.".to_owned(),
            String::new(),
            vec![1],
        ),
    ]
}

/// Where the components `s` still needs come from, while it needs one.
#[must_use]
pub fn where_from(s: &ScribeSpell) -> String {
    if !matches!(Stands::of(s), Stands::Needs(_)) {
        return String::new();
    }
    let scarab = s.missing.iter().any(|m| m == "Mana Scarab");
    let other = s.missing.iter().any(|m| m != "Mana Scarab");
    let mut out: Vec<&str> = Vec::new();
    if other {
        out.push(DROPS);
    }
    if scarab {
        out.push(SCARABS);
    }
    if other {
        out.push(EXCHANGER);
    }
    out.join(" ")
}

/// A spell's picture in `r`, as the spellbook composes it, faded for a spell already known.
fn spell_picture(p: &mut Painter<'_>, [icon, power, bitfield]: &[u32; 3], r: Rect, faded: bool) {
    use crate::art::AcArt as _;
    if *icon == 0 {
        return;
    }
    if let Some(sprite) = p
        .art
        .ac_spell(*icon, *power, *bitfield)
        .or_else(|| p.art.ac_icon(*icon))
    {
        p.sprite(&sprite, r, if faded { 0x90FF_FFFF } else { WHITE });
    }
}

/// The `/ra scribe` words for `verb` and the recipe `name`, as typing it would split them.
fn named(verb: &str, name: &str) -> Vec<String> {
    let mut w = vec!["scribe".to_owned(), verb.to_owned()];
    w.extend(name.split_whitespace().map(str::to_owned));
    w
}

impl Windows {
    /// A button of the tab: whether it was pressed.
    fn scribe_button(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        name: &str,
        label: &str,
        (enabled, lit): (bool, bool),
    ) -> bool {
        self.scribe.controls.push((name.to_owned(), r));
        self.scribe.texts.push(label.to_owned());
        kit::button_lit(p, ctx, r, label, enabled, lit)
    }

    /// The picture of `s`'s part `i` in `r`, faded while none is carried, with how many are
    /// carried in its corner and its name and count under the pointer.
    fn scribe_part(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        s: &ScribeSpell,
        i: usize,
        r: Rect,
    ) {
        use crate::art::AcArt as _;
        let Some((name, count)) = s.parts.get(i) else {
            return;
        };
        let [icon, under, over] = s.icons.get(i).copied().unwrap_or_default();
        let some = |v: u32| (v != 0).then_some(v);
        let item = crate::ui::game::Item {
            ac_icon: some(icon),
            underlay: some(under),
            overlay: some(over),
            ..crate::ui::game::Item::default()
        };
        let shade = if *count > 0 { WHITE } else { 0x70FF_FFFF };
        if let Some(sprite) = p.art.ac_item(&item).or_else(|| p.art.ac_icon(icon)) {
            p.sprite(&sprite, r, shade);
        } else {
            kit::panel(p, r, 0.4);
        }
        let k = p.scale;
        let small = TextStyle::new(
            Family::Body,
            11.0,
            if *count > 0 {
                0xFFFF_FFFF
            } else {
                super::notebook::RUNNING_COLOUR
            },
        )
        .edge(ctx.colours.edge());
        let n = count.to_string();
        let nw = p.measure(&small, &n);
        p.text(&small, r.right() - nw - 1.0 * k, r.bottom() - 13.0 * k, &n);
        self.scribe.texts.push(format!("{name} x{count}"));
        self.scribe
            .controls
            .push((format!("scribe part {name}"), r));
        if ctx.over(&r) {
            let have = if *count == 1 {
                "You carry 1.".to_owned()
            } else {
                format!("You carry {count}.")
            };
            self.tip = Some((name.clone(), vec![have]));
        }
    }

    /// A line of text the tab shows, kept for tests.
    fn scribe_text(&mut self, p: &mut Painter<'_>, style: &TextStyle, x: f32, y: f32, t: &str) {
        p.text(style, x, y, t);
        self.scribe.texts.push(t.to_owned());
    }

    /// The Research tab under the Spellbook's tabs, in `body`.
    #[allow(clippy::too_many_lines)]
    pub(super) fn research_tab(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let gold =
            TextStyle::new(Family::Body, 12.0, ctx.colours.heading()).edge(ctx.colours.edge());
        self.scribe.controls.clear();
        self.scribe.texts.clear();
        let Some(view) = self.automation.view.scribe.clone() else {
            return;
        };
        let mut y = body.y + 32.0 * k;
        self.scribe_text(p, &text, body.x + 4.0 * k, y, &ready_line(&view));
        y += 22.0 * k;
        // The list's column: Search, the filters and the spells.
        let col = Rect::new(body.x, y, body.w * 0.42, body.bottom() - y - 4.0 * k);
        let fr = Rect::new(col.x, y, col.w, 30.0 * k);
        self.scribe.controls.push(("scribe search".to_owned(), fr));
        let mut find = std::mem::take(&mut self.scribe.find);
        let _ = kit::filter_box(
            p,
            ctx,
            fr,
            &mut find,
            &mut self.typing_field,
            FIND_FIELD,
            SEARCH_HINT,
        );
        self.scribe.find = find;
        y += 36.0 * k;
        let mut fx = col.x;
        let void = view.spells.iter().any(|s| s.school == 5);
        for (label, school) in FILTERS {
            if school == 5 && !void {
                continue;
            }
            let bw = kit::button_label_width(p, label) + 18.0 * k;
            if fx + bw > col.right() {
                fx = col.x;
                y += 28.0 * k;
            }
            let r = Rect::new(fx, y, bw, 24.0 * k);
            let lit = if school == 0 {
                self.scribe.unknown_only
            } else {
                self.scribe.schools & (1 << school) != 0
            };
            if self.scribe_button(
                p,
                ctx,
                r,
                &format!("scribe filter {label}"),
                label,
                (true, lit),
            ) {
                if school == 0 {
                    self.scribe.unknown_only = !lit;
                } else {
                    self.scribe.schools ^= 1 << school;
                }
                self.scribe.scroll = 0.0;
            }
            fx += bw + 5.0 * k;
        }
        y += 30.0 * k;
        let area = Rect::new(col.x, y, col.w, (col.bottom() - y).max(0.0));
        let rows = listed(&view, &self.scribe);
        if self
            .scribe
            .chosen
            .as_ref()
            .is_none_or(|c| !rows.iter().any(|s| &s.name == c))
        {
            self.scribe.chosen = rows.first().map(|s| s.name.clone());
        }
        let row_h = 28.0 * k;
        #[allow(clippy::cast_precision_loss)]
        let content = row_h * rows.len() as f32;
        let mut scroll = self.scribe.scroll;
        let offset = kit::scroll(p, ctx, area, content, &mut scroll);
        self.scribe.scroll = scroll;
        let bar = if content > area.h {
            kit::scrollbar_width(p).map_or(8.0 * k, |w| (w + 4.0) * k)
        } else {
            4.0 * k
        };
        if rows.is_empty() {
            self.scribe_text(p, &dim, area.x + 6.0 * k, area.y + 4.0 * k, NOTHING_SHOWN);
        }
        p.list.push_clip(area);
        for (i, s) in rows.iter().enumerate() {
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
            let on = self.scribe.chosen.as_deref() == Some(s.name.as_str());
            if on || ctx.input.hover(&row) {
                kit::list_highlight(p, row, on);
            }
            let stands = Stands::of(s);
            let tag = stands.tag();
            let tag_style = stands.colour().map_or(dim, |c| dim.colour(c));
            let tag_w = p.measure(&tag_style, &tag);
            p.text(
                &tag_style,
                row.right() - tag_w - 6.0 * k,
                row.y + 6.0 * k,
                &tag,
            );
            let name_style = if stands == Stands::Known { dim } else { text };
            let icon_r = Rect::new(row.x + 3.0 * k, row.y + 1.0 * k, 24.0 * k, 24.0 * k);
            spell_picture(p, &s.spell_icon, icon_r, stands == Stands::Known);
            let name_x = icon_r.right() + 6.0 * k;
            let shown = p.fit(
                &name_style,
                &s.name,
                row.right() - tag_w - 12.0 * k - name_x,
            );
            p.text(&name_style, name_x, row.y + 5.0 * k, &shown);
            // A name cut short is given whole under the pointer.
            if shown != s.name && ctx.over(&row) {
                self.tip = Some((s.spell_name.clone(), Vec::new()));
            }
            self.scribe.texts.push(format!("{} | {tag}", s.name));
            self.scribe
                .controls
                .push((format!("scribe spell {}", s.name), row));
            if ctx.over(&row) && ctx.input.clicked(&row) && row.y >= area.y {
                self.scribe.chosen = Some(s.name.clone());
            }
        }
        p.list.pop_clip();
        // The chosen spell beside the list.
        let pane = Rect::new(
            col.right() + 12.0 * k,
            body.y + 54.0 * k,
            body.right() - col.right() - 12.0 * k,
            body.bottom() - body.y - 58.0 * k,
        );
        kit::panel(p, pane, 0.5);
        let Some(s) = self
            .scribe
            .chosen
            .as_ref()
            .and_then(|c| view.spells.iter().find(|s| &s.name == c))
            .cloned()
        else {
            p.text_in(&dim, pane, Align::Centre, CHOOSE);
            self.scribe.texts.push(CHOOSE.to_owned());
            return;
        };
        out.examine_spell = Some(s.spell);
        let (left, top, right, bottom) = kit::panel_inset(p);
        let x = pane.x + left;
        let foot = pane.bottom() - bottom;
        // The step running keeps the foot of the pane.
        let busy = view.step.is_some();
        let room = if busy { foot - 32.0 * k } else { foot };
        let whole_w = pane.w - left - right;
        let area = Rect::new(x, pane.y + top, whole_w, room - pane.y - top);
        let inner_pane = self.scribe.pane.begin(p, ctx, area, &s.name);
        let w = inner_pane.w;
        let mut y = inner_pane.y;
        let head = TextStyle::new(Family::Body, 15.0, 0xFFFF_FFFF).edge(ctx.colours.edge());
        // The spell's picture, and its name whole beside it, on two lines where it needs them.
        let pic = Rect::new(x, y, 40.0 * k, 40.0 * k);
        spell_picture(p, &s.spell_icon, pic, false);
        self.scribe.texts.push(s.spell_name.clone());
        let top = y;
        for l in p
            .wrap(&head, &s.spell_name, w - 50.0 * k)
            .into_iter()
            .take(2)
        {
            p.text(&head, x + 50.0 * k, y, &l);
            y += 20.0 * k;
        }
        let about = format!(
            "{}. {}",
            words::school_name(s.school),
            if s.known {
                "You know it."
            } else {
                "You don't know it yet."
            }
        );
        self.scribe.texts.push(about.clone());
        for l in p.wrap(&dim, &about, w - 50.0 * k) {
            p.text(&dim, x + 50.0 * k, y, &l);
            y += 16.0 * k;
        }
        y = y.max(top + 42.0 * k) + 4.0 * k;
        if let Some((_, d)) = state.spell_detail.as_ref().filter(|(id, _)| *id == s.spell) {
            for l in p.wrap(&dim, &d.description, w).into_iter().take(3) {
                self.scribe_text(p, &dim, x, y, &l);
                y += 16.0 * k;
            }
        }
        y += 6.0 * k;
        // Next: what to do, where components come from while one is missing, and its buttons.
        let (say, buttons) = next(&s);
        let inner = w - 16.0 * k;
        let said = p.wrap(&text, &say, inner);
        let from = where_from(&s);
        let whence = if from.is_empty() {
            Vec::new()
        } else {
            p.wrap(&dim, &from, inner)
        };
        // The buttons, a row each while two don't fit side by side.
        let widths: Vec<f32> = buttons
            .iter()
            .map(|l| kit::button_label_width(p, l) + 24.0 * k)
            .collect();
        let one_row =
            widths.iter().sum::<f32>() + 8.0 * k * widths.len().saturating_sub(1) as f32 <= inner;
        let button_rows = if buttons.is_empty() {
            0.0
        } else if one_row {
            1.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            let n = buttons.len() as f32;
            n
        };
        #[allow(clippy::cast_precision_loss)]
        let box_h = 26.0 * k
            + said.len() as f32 * 17.0 * k
            + whence.len() as f32 * 15.0 * k
            + if whence.is_empty() { 0.0 } else { 4.0 * k }
            + button_rows * 32.0 * k
            + 6.0 * k;
        let next_box = Rect::new(x, y, w, box_h);
        p.outline(next_box, 1.0 * k, ctx.colours.heading());
        self.scribe_text(p, &gold, x + 8.0 * k, y + 5.0 * k, "Next");
        let mut ny = y + 22.0 * k;
        self.scribe.texts.push(say.clone());
        for l in said {
            p.text(&text, x + 8.0 * k, ny, &l);
            ny += 17.0 * k;
        }
        if !whence.is_empty() {
            self.scribe.texts.push(from.clone());
            ny += 4.0 * k;
            for l in whence {
                p.text(&dim, x + 8.0 * k, ny, &l);
                ny += 15.0 * k;
            }
        }
        let mut bx = x + 8.0 * k;
        for (label, bw) in buttons.into_iter().zip(widths) {
            let r = Rect::new(bx, ny + 6.0 * k, bw, 26.0 * k);
            if self.scribe_button(p, ctx, r, &format!("scribe {label}"), label, (!busy, false)) {
                let words = match label {
                    RESEARCH_AND_READ | RESEARCH => {
                        let after = if label == RESEARCH { "off" } else { "on" };
                        self.automation_word(&["scribe", "readafter", after]);
                        named("make", &s.name)
                    }
                    _ => named("read", &s.name),
                };
                self.automation
                    .request(super::automation::AutomationRequest::Word(words));
            }
            if one_row {
                bx += bw + 8.0 * k;
            } else {
                ny += 32.0 * k;
            }
        }
        y += box_h + 10.0 * k;
        // The steps: a status beside its title or under it where it doesn't fit, and the
        // pictures of the components it uses beside how it is done, with how many you carry.
        let icon = 28.0 * k;
        for (n, (title, how, status, uses)) in steps(&s).into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let icons_w = uses.len() as f32 * (icon + 4.0 * k);
            let how_x = x + 20.0 * k + icons_w + 4.0 * k;
            let hows = p.wrap(&dim, &how, x + w - how_x);
            let title_w = p.measure(&text, &title);
            let colour = match status.split(' ').next() {
                Some("Ready") => super::notebook::READY_COLOUR,
                Some("Needs") => super::notebook::RUNNING_COLOUR,
                _ => ctx.colours.dim(),
            };
            let ring = dim.colour(colour);
            let status_w = p.measure(&ring, &status);
            let beside = title_w + status_w + 30.0 * k <= w;
            p.text(&ring, x + 2.0 * k, y + 1.0 * k, &format!("{}", n + 1));
            self.scribe_text(p, &text, x + 20.0 * k, y, &title);
            if !status.is_empty() {
                self.scribe.texts.push(format!("{title} | {status}"));
                if beside {
                    p.text(&ring, x + w - status_w, y + 1.0 * k, &status);
                } else {
                    y += 17.0 * k;
                    let fitted = p.fit(&ring, &status, w - 20.0 * k);
                    p.text(&ring, x + 20.0 * k, y - 1.0 * k, &fitted);
                    y -= 2.0 * k;
                }
            }
            y += 22.0 * k;
            let mut ix = x + 20.0 * k;
            for i in uses {
                let r = Rect::new(ix, y, icon, icon);
                self.scribe_part(p, ctx, &s, i, r);
                ix += icon + 4.0 * k;
            }
            let mut hy = y;
            for l in &hows {
                self.scribe_text(p, &dim, how_x, hy, l);
                hy += 15.0 * k;
            }
            y += (hy - y).max(icon + 2.0 * k) + 6.0 * k;
        }
        let mut recipe = self.scribe.pane;
        recipe.end(p, inner_pane, y - 6.0 * k);
        self.scribe.pane = recipe;
        let w = whole_w;
        // The step running, with Stop.
        if let Some(step) = &view.step {
            let stop_w = kit::button_label_width(p, STOP) + 24.0 * k;
            let sr = Rect::new(x + w - stop_w, foot - 26.0 * k, stop_w, 26.0 * k);
            let line = format!("Now: {step}.");
            let fitted = p.fit(&text, &line, w - stop_w - 8.0 * k);
            p.text_in(
                &text,
                Rect::new(x, sr.y, w - stop_w, sr.h),
                Align::Left,
                &fitted,
            );
            self.scribe.texts.push(line);
            if self.scribe_button(p, ctx, sr, "scribe stop", STOP, (true, false)) {
                self.automation_word(&["scribe", "stop"]);
            }
        }
    }
}
