//! The party list of a large fellowship: each member a filigree capsule that is their health bar,
//! their number in a medallion of the same leather and metal at its left. The capsule's foot
//! carries stamina and mana as two thin bars. Members stand in columns of ten.

use pyreal_client_contract::UiRequest;
use pyreal_client_model::dereth_extensions::FellowMode;
use pyreal_primitives::ObjectId;

use crate::art::Family;
use crate::draw::{with_alpha, Argb, Rect, WHITE};
use crate::options::KeyLayout;
use crate::ui::colours;
use crate::ui::game::{GameState, Vital};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

use super::{glyphs, Hud};

/// How large the party list draws its members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PartySize {
    /// By the fellowship's size.
    #[default]
    Automatic,
    Full,
    Small,
    Smallest,
}

/// The members [`PartySize::Automatic`] still shows in full, and those it still shows small.
const FULL_TO: usize = 5;
const SMALL_TO: usize = 10;

impl PartySize {
    /// Every size, in the order Settings lists them.
    pub const ALL: [Self; 4] = [Self::Automatic, Self::Full, Self::Small, Self::Smallest];

    /// Its name in Settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Full => "Full",
            Self::Small => "Small",
            Self::Smallest => "Smallest",
        }
    }

    /// Its word in the settings file.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Full => "full",
            Self::Small => "small",
            Self::Smallest => "smallest",
        }
    }

    /// The size a settings file's word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.word() == word.trim())
    }

    /// The size a fellowship of `members` is drawn at, never [`Self::Automatic`].
    #[must_use]
    pub const fn of(self, members: usize) -> Self {
        match self {
            Self::Automatic if members <= FULL_TO => Self::Full,
            Self::Automatic if members <= SMALL_TO => Self::Small,
            Self::Automatic => Self::Smallest,
            chosen => chosen,
        }
    }
}

/// The members in a column.
const COLUMN: usize = 10;

/// A capsule's measures, in interface units.
struct Measures {
    size: (f32, f32),
    step: (f32, f32),
    name: f32,
    value: f32,
    number: f32,
    /// How tall the stamina and mana bars are.
    foot: f32,
}

const SMALL: Measures = Measures {
    size: (200.0, 26.0),
    step: (204.0, 30.0),
    name: 14.0,
    value: 14.0,
    number: 11.0,
    foot: 4.0,
};
const SMALLEST: Measures = Measures {
    size: (163.0, 22.0),
    step: (167.0, 26.0),
    name: 13.0,
    value: 13.0,
    number: 10.0,
    foot: 3.0,
};

const fn measures(size: PartySize) -> &'static Measures {
    match size {
        PartySize::Smallest => &SMALLEST,
        _ => &SMALL,
    }
}

/// Where member `i` of a list drawn `size` stands, in interface units from the list's top left.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn member_at(size: PartySize, i: usize) -> Rect {
    let m = measures(size);
    Rect::new(
        (i / COLUMN) as f32 * m.step.0,
        (i % COLUMN) as f32 * m.step.1,
        m.size.0,
        m.size.1,
    )
}

/// How a member stands, as the list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Here,
    /// Not on the radar.
    Away,
    Dead,
    /// Their health has not arrived yet.
    Unknown,
}

/// A member's row.
pub(super) struct Member<'a> {
    pub name: &'a str,
    pub vitals: [Vital; 3],
    pub leader: bool,
}

/// How member `row` with health `hp` stands.
#[must_use]
pub fn standing(state: &GameState, row: usize, hp: Vital) -> Standing {
    if hp.max == 0 {
        Standing::Unknown
    } else if hp.current == 0 {
        Standing::Dead
    } else if row == 0 || super::fellow_in_reach(state, row).is_some() {
        Standing::Here
    } else {
        Standing::Away
    }
}

/// The text and marks of a member out of the fight.
const GREY: Argb = 0xFFA4_A6AA;
const CREAM: Argb = 0xFFF6_EEDC;
const OWN_GOLD: Argb = 0xFFF0_CE78;
/// The capsule's tint near death, over its lit art.
const DANGER: Argb = 0xFFFF_6A50;
/// The tint of the selected member's outer rim.
const SELECTED_RIM: Argb = 0xFFFF_F4D0;
/// The dark edge round the words on the health.
const EDGE: Argb = 0xFF10_0604;

/// What a capsule is drawn from.
struct Look<'a> {
    member: &'a Member<'a>,
    number: usize,
    standing: Standing,
    selected: bool,
    over: bool,
    low: bool,
    /// An AI Player's mode, `Some(None)` while it is not known.
    ai: Option<Option<FellowMode>>,
}

impl Look<'_> {
    fn here(&self) -> bool {
        self.standing == Standing::Here
    }

    fn gone(&self) -> bool {
        matches!(self.standing, Standing::Dead | Standing::Unknown)
    }
}

/// The capsule `r`, its medallion and what they say; where its mode icon was drawn, if any.
fn capsule(p: &mut Painter<'_>, r: Rect, m: &Measures, o: &Look<'_>) -> Option<Rect> {
    let k = p.scale;
    let (lit, tint) = match o.standing {
        _ if o.selected => (true, WHITE),
        Standing::Dead | Standing::Unknown => (o.over, 0xFF80_8488),
        _ if o.low => (true, DANGER),
        Standing::Away => (o.over, 0xFF94_9088),
        Standing::Here => (o.over, WHITE),
    };
    let art = if lit { "button.hover" } else { "button.normal" };
    // The medallion is the capsule's own two caps closed on each other, so its ground and its rim
    // are the capsule's in every color scheme.
    let disc = Rect::new(r.x, r.y, r.h, r.h);
    let bar = Rect::new(
        r.x + (r.h * 0.55).round(),
        r.y + k,
        r.w - (r.h * 0.55).round(),
        r.h - 2.0 * k,
    );
    // The selected member's rim is doubled.
    if o.selected {
        let wide = |r: Rect| r.inset(-1.5 * k);
        p.halves(art, wide(bar), SELECTED_RIM);
        p.halves(art, wide(disc), SELECTED_RIM);
    }
    if !p.halves(art, bar, tint) {
        p.fill(bar, 0xE010_1418);
        p.outline(bar, k, 0xFF9A_7440);
    }
    let bk = bar.h / 28.0;
    let left = disc.right() - k;
    let top = (bar.y + 4.0 * bk).round();
    let field = Rect::new(
        left,
        top,
        (bar.right() - 11.0 * bk).round() - left,
        (bar.bottom() - 4.0 * bk).round() - top,
    );
    let foot = if o.gone() { 0.0 } else { (m.foot * k).round() };
    let gap = if o.gone() { 0.0 } else { k.max(1.0).round() };
    // A dark line parts the health from the two bars at its foot, and those from the rim.
    let body = Rect::new(field.x, field.y, field.w, field.h - foot - 2.0 * gap);
    p.fill(field, 0xE008_0A0C);
    if !o.gone() {
        let a = if o.here() { 1.0 } else { 0.45 };
        let [hp, sp, mp] = o.member.vitals.map(|v| v.ratio());
        fill_bar(p, body, hp, colours::HEALTH, a);
        let half = ((field.w - gap) / 2.0).round();
        let y = body.bottom() + gap;
        let left = Rect::new(field.x, y, half, foot);
        let right = Rect::new(field.x + half + gap, y, field.w - half - gap, foot);
        fill_bar(p, left, sp, colours::STAMINA, a);
        fill_bar(p, right, mp, colours::MANA, a);
    }
    let mode = words(p, body, m, o);
    if !p.halves(art, disc, tint) {
        p.fill(disc, 0xE010_1418);
        p.outline(disc, k, 0xFF9A_7440);
    }
    clear_medallion(p, art, disc, tint);
    let number = TextStyle::new(
        Family::Numerals,
        if o.number > 9 {
            m.number - 1.0
        } else {
            m.number
        },
        match o.standing {
            Standing::Here if o.number == 1 => OWN_GOLD,
            Standing::Here => CREAM,
            _ => GREY,
        },
    )
    .edge(EDGE);
    let down = if o.member.leader { 2.0 * k } else { 0.0 };
    p.text_in(
        &number,
        disc.offset(0.0, down),
        Align::Centre,
        &o.number.to_string(),
    );
    // The leader's crown rests on the medallion's rim.
    if o.member.leader {
        let side = 15.0 * k;
        let at = Rect::new(disc.x + (disc.w - side) / 2.0, disc.y - 5.0 * k, side, side);
        if let Some(crown) = p.art.piece("icon.crown", side / 32.0) {
            p.sprite(&crown, at, WHITE);
        }
    }
    mode
}

/// The caps' filigree inside the medallion `disc` covered with the capsule's own plain ground, so
/// the number stands clear: three bands that together keep inside its rim.
fn clear_medallion(p: &mut Painter<'_>, art: &str, disc: Rect, tint: Argb) {
    let k = disc.h / 28.0;
    let Some(ground) = p.art.piece(&format!("{art}.mid"), k) else {
        return;
    };
    for (half_w, half_h) in [(9.4, 3.6), (7.2, 7.0), (3.8, 9.2)] {
        let band = ground.sub(0.0, 14.0 - half_h, half_w * 2.0, half_h * 2.0);
        let at = Rect::new(
            disc.x + disc.w / 2.0 - half_w * k,
            disc.y + (14.0 - half_h) * k,
            half_w * 2.0 * k,
            half_h * 2.0 * k,
        );
        p.sprite(&band, at, tint);
    }
}

/// The vitals' own fill over `share` of `r` in `colour`, as the bars at the top of the screen.
fn fill_bar(p: &mut Painter<'_>, r: Rect, share: f32, colour: Argb, alpha: f32) {
    let shown = Rect::new(r.x, r.y, (r.w * share.clamp(0.0, 1.0)).round(), r.h);
    if shown.w <= 0.0 {
        return;
    }
    let colour = with_alpha(colour, alpha);
    match p.art.piece("gauge.fill", r.h / 10.0) {
        Some(strip) => p.tiled(&strip, shown, r.h / strip.h.max(1.0), colour),
        None => p.fill_as_is(shown, colour),
    }
}

/// The name, the marks after it and the health over `body`; where the mode icon was drawn.
fn words(p: &mut Painter<'_>, body: Rect, m: &Measures, o: &Look<'_>) -> Option<Rect> {
    let k = p.scale;
    let colour = match o.standing {
        Standing::Here if o.number == 1 => OWN_GOLD,
        Standing::Here => CREAM,
        _ => GREY,
    };
    let name = TextStyle::new(Family::Body, m.name, colour).edge(EDGE);
    let (value, says) = match o.standing {
        Standing::Dead => ("Dead".to_owned(), true),
        Standing::Unknown => ("...".to_owned(), true),
        _ => (o.member.vitals[0].current.to_string(), false),
    };
    let value_style = if says {
        TextStyle::new(Family::Body, 12.0, GREY).edge(EDGE)
    } else {
        let colour = if o.here() { WHITE } else { GREY };
        TextStyle::new(Family::BarNumbers, m.value, colour).edge(0xFF33_2211)
    };
    let pad = 3.0 * k;
    let vw = p.measure(&value_style, &value);
    let right = body.right() - pad - vw;
    p.text_in(
        &value_style,
        Rect::new(right, body.y, vw, body.h),
        Align::Left,
        &value,
    );
    let side = 12.0 * k;
    let dead = o.standing == Standing::Dead;
    let marks = f32::from(u8::from(o.ai.is_some()) + u8::from(dead)) * (side + pad);
    let left = body.x + pad;
    let shown = p.fit(&name, o.member.name, right - pad - left - marks);
    let w = p.measure(&name, &shown);
    p.text_in(
        &name,
        Rect::new(left, body.y, w.max(1.0), body.h),
        Align::Left,
        &shown,
    );
    let mut at = Rect::new(left + w + pad, body.y + (body.h - side) / 2.0, side, side);
    if dead {
        glyphs::draw(p, glyphs::TOMBSTONE, at, 0xFFC8_CCD2, 0xFF22_2428);
        at.x += side + pad;
    }
    o.ai.map(|mode| {
        const GOLD: Argb = 0xFFE8_C060;
        p.fill(at, GOLD);
        p.outline(at, k, 0xFF40_2808);
        if let Some(mode) = mode {
            let inner = at.inset(1.5 * k);
            glyphs::draw(p, super::mode_glyph(mode), inner, 0xFF20_1000, GOLD);
        }
        at
    })
}

impl Hud {
    /// The party list at `size` with its top left at `(x, y)`, near death under `low` of health.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn party_medallions(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
        members: &[Member<'_>],
        (x, y): (f32, f32),
        (size, low): (PartySize, f32),
    ) {
        let k = p.scale;
        let m = measures(size);
        let leads = super::leads_fellowship(state);
        let place = |i: usize| {
            let u = member_at(size, i);
            Rect::new(x + u.x * k, y + u.y * k, u.w * k, u.h * k)
        };
        // The open choice of an AI Player's mode lies over the rows and takes the pointer first.
        let choice = self.party_modes.and_then(|id| {
            let row = (1..members.len())
                .find(|i| super::party_member(state, *i, members[*i].name) == Some(id))?;
            // Over the row under the member's, or the one above, so the list keeps its bounds.
            let r = place(row);
            let bottom = place((members.len() - 1).min(COLUMN - 1)).bottom();
            let (w, h) = (126.0 * k, 26.0 * k);
            let step = m.step.1 * k;
            let y = if r.y + step + h > bottom {
                r.y - step
            } else {
                r.y + step
            };
            Some((id, Rect::new(r.right() - w, y, w, h)))
        });
        if choice.is_none() {
            self.party_modes = None;
        }
        let on_choice = choice.is_some_and(|(_, r)| ctx.over(&r));
        // A row takes the press it is clicked with, so whether there was one is read first.
        let pressed_off = ctx.input.pressed[0] && !on_choice;
        let mut toggled = None;
        for (i, member) in members.iter().enumerate() {
            let r = place(i);
            let id = super::party_member(state, i, member.name);
            let standing = standing(state, i, member.vitals[0]);
            let ai = super::party_ai(state, i, member.name);
            let mode = ai.and_then(|a| FellowMode::from_word(&a.mode));
            let over = !on_choice && ctx.over(&r);
            let look = Look {
                member,
                number: i + 1,
                standing,
                selected: id.is_some() && state.target.as_ref().map(|t| t.id) == id,
                over,
                low: matches!(standing, Standing::Here | Standing::Away)
                    && member.vitals[0].ratio() < low,
                ai: ai.map(|_| mode),
            };
            let icon = capsule(p, r, m, &look);
            if !over {
                continue;
            }
            if let (Some(icon), Some(ai)) = (icon, ai) {
                if ctx.over(&icon) {
                    let mut lines: Vec<String> = mode.iter().map(|m| m.says().to_owned()).collect();
                    if leads {
                        lines.push("Click to choose a mode.".to_owned());
                    }
                    // Its tooltip would cover the modes it has opened.
                    if self.party_modes != Some(ai.id) {
                        let title = mode.map_or_else(
                            || ai.name.clone(),
                            |m| format!("{}: {}", ai.name, m.name()),
                        );
                        self.tip(title, lines);
                    }
                    if leads && ctx.input.clicked(&icon) {
                        toggled = Some(ai.id);
                    }
                    if leads {
                        continue;
                    }
                }
            }
            if ctx.input.clicked(&r) {
                if let Some(id) = id {
                    out.requests.push(UiRequest::Select(id));
                }
            }
            if self.tip.is_none() {
                let lines = member_lines(state, i, member, standing, self.key_layout);
                self.tip(member.name, lines);
            }
        }
        if let Some(id) = toggled {
            self.party_modes = (self.party_modes != Some(id)).then_some(id);
            return;
        }
        let Some((id, r)) = choice else { return };
        let Some(ai) = state
            .ai_fellows
            .iter()
            .find(|a| a.id == id && a.in_fellowship)
        else {
            self.party_modes = None;
            return;
        };
        kit::plain_ground(p, r);
        let asked = out.requests.len();
        let icons = Rect::new(r.x + 5.0 * k, r.y + 3.0 * k, 0.0, 20.0 * k);
        self.ai_mode_icons(p, ctx, icons, ai, leads, out);
        // A mode chosen or a press anywhere else closes it.
        if out.requests.len() > asked || pressed_off || !leads {
            self.party_modes = None;
        }
    }
}

/// The tooltip's lines for member `row`.
fn member_lines(
    state: &GameState,
    row: usize,
    member: &Member<'_>,
    standing: Standing,
    keys: KeyLayout,
) -> Vec<String> {
    let level = super::party_level(state, row, member.name);
    let mut lines = Vec::new();
    if level > 0 {
        lines.push(format!("Level {level}"));
    }
    if member.leader {
        lines.push("Fellowship leader".to_owned());
    }
    if standing == Standing::Unknown {
        lines.push("Health not known yet".to_owned());
        return lines;
    }
    for (name, v) in ["Health", "Stamina", "Mana"].iter().zip(member.vitals) {
        lines.push(format!("{name} {} / {}", v.current, v.max));
    }
    match standing {
        Standing::Dead => lines.push("Dead".to_owned()),
        Standing::Away => lines.push("Out of range".to_owned()),
        // F1 to F9 select the first nine, with Shift where the keys alone open windows.
        Standing::Here if row < 9 => {
            let shift = if keys == KeyLayout::Modern {
                ""
            } else {
                "Shift+"
            };
            lines.push(format!("Press {shift}F{} to select", row + 1));
        }
        _ => {}
    }
    lines
}

impl Hud {
    /// The AI Player whose modes are open to choose from.
    #[must_use]
    pub const fn party_modes_open(&self) -> Option<ObjectId> {
        self.party_modes
    }
}
