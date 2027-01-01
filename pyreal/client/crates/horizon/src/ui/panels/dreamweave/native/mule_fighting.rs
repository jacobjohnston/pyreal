//! The Mule page's Fighting view: the mule that fights beside the character outside town. Its
//! level and record come from `/mule status`, its duels from DreamWeave's lines and `/mk`, and
//! the mule itself is the creature near the character named for it.

use pyreal_client_contract::UiRequest;
use pyreal_primitives::num::math::hypotf;

use super::mule_page::RED;
use super::{titled, Mark, Page, Styles, GOLD, GREEN};
use crate::draw::Rect;
use crate::ui::game::{Blip, BlipKind, GameState};
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter};
use crate::ui::panels::dreamweave::mule;
use crate::ui::panels::dreamweave::mule_style::{Choice, Kind};
use crate::ui::panels::dreamweave::DreamWeave;
use crate::ui::panels::info::time_left_exact;
use crate::ui::panels::item_counts::thousands as grouped;
use crate::ui::quiet::Ask;
use crate::ui::Outcome;

/// The view's words on its duels.
pub const DUELS_HOW: &str = "Nearby mules from different accounts duel automatically. Each win awards 2 Marks of the Hopeslayer, up to 50 per day. After a loss, your mule stops dueling for one hour unless you resume duels early.";

/// The view's words on the role and element.
pub const STYLE_HOW: &str =
    "Your mule takes a new role or element the next time you summon it. Each look keeps its own.";

/// The view's place among the Mule page's.
const FIGHTING_VIEW: usize = 5;

/// The character's fighting mule, when it is near.
#[must_use]
pub fn fighter(state: &GameState) -> Option<&Blip> {
    let name = mule::fighter_name(&state.name);
    state
        .targets
        .iter()
        .find(|b| matches!(b.kind, BlipKind::Creature | BlipKind::Npc) && b.name == name)
}

/// What the view says with no fighting mule near: the storage the mule opens in town is another
/// creature, and takes its items in the Shop window.
#[must_use]
pub fn not_beside(state: &GameState) -> [&'static str; 2] {
    let vault = mule::vault_name(&state.name);
    if state
        .targets
        .iter()
        .any(|b| matches!(b.kind, BlipKind::Creature | BlipKind::Npc) && b.name == vault)
    {
        [
            "Your mule is here for storage, not to fight.",
            "Use it, then drag items to Sell in its Shop window.",
        ]
    } else {
        ["Your fighting mule is not nearby.", ""]
    }
}

#[allow(clippy::cast_precision_loss)]
// LINT-OK: seconds of an hour at most.
pub(super) fn left(seconds: u64) -> String {
    time_left_exact(seconds as f64)
}

impl DreamWeave {
    pub(super) fn fighting_view(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        pg: &mut Page<'_>,
        st: &Styles,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        let lw = r.w * 0.48;
        let left_col = Rect::new(r.x, r.y, lw, r.h);
        let right_col = Rect::new(r.x + lw + 16.0 * k, r.y, r.w - lw - 16.0 * k, r.h);
        let y = self.fighter_record(p, ctx, left_col, st);
        let style = Rect::new(left_col.x, y, left_col.w, r.bottom() - y);
        let y = self.fighter_near(p, ctx, right_col, pg.state, st, out);
        let duels = Rect::new(right_col.x, y, right_col.w, r.bottom() - y);
        self.fighter_duels(p, ctx, duels, pg.state.wall, st);
        // Last: an open list stands over the rest.
        self.fighter_style(p, ctx, style, st);
    }

    /// The Mule page is on its Fighting view.
    #[must_use]
    pub fn on_fighting_view(&self) -> bool {
        self.page == super::MULE_PAGE && self.mule.view == FIGHTING_VIEW
    }

    /// The role and element the mule's look fights with, each chosen from a list.
    fn fighter_style(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, r: Rect, st: &Styles) {
        let k = p.scale;
        let mark = Mark::Piece("icon.swords");
        titled(p, &st.card, r.x, r.y, mark, "Fighting Style");
        let well = Rect::new(r.x, r.y + 24.0 * k, r.w, 72.0 * k);
        kit::well(p, well);
        let x = well.x + 10.0 * k;
        let w = well.w - 20.0 * k;
        let bw = (w * 0.68).min(250.0 * k);
        let row_of = |kind: Kind| {
            let down = if kind == Kind::Role { 9.0 } else { 39.0 };
            Rect::new(x, well.y + down * k, w, 24.0 * k)
        };
        let box_of = |kind: Kind| {
            let row = row_of(kind);
            Rect::new(row.right() - bw, row.y, bw, row.h)
        };
        // An open list stands over what is under it.
        let occluders = ctx.input.occluders.len();
        let mut list = None;
        if let Some(kind) = self.mule.style.open {
            let names = self
                .mule
                .style
                .get(kind)
                .map_or_else(Vec::new, Choice::names);
            if names.is_empty() || kit::dropdown_dismissed(p, ctx, box_of(kind), names.len()) {
                self.mule.style.open = None;
            } else {
                let over = kit::dropdown_list_rect(p, box_of(kind), names.len());
                ctx.input.occluders.push(over);
                list = Some((kind, names));
            }
        }
        for (kind, ask) in Kind::BOTH
            .into_iter()
            .zip([Ask::MuleRole, Ask::MuleElement])
        {
            let row = row_of(kind);
            p.text_in(&st.text, row, Align::Left, kind.label());
            let Some(choice) = self.mule.style.get(kind).cloned() else {
                if self.reading(ask) || self.reading(Ask::MuleStatus) {
                    self.value_busy(p, ctx, &st.dim, row, Align::Right, ask);
                } else {
                    let status = self.mule.status.as_ref();
                    let told = status.and_then(|s| match kind {
                        Kind::Role => s.role.clone(),
                        Kind::Element => s.element.clone(),
                    });
                    let text = told.unwrap_or_else(|| "Not read yet".to_owned());
                    p.text_in(&st.dim, row, Align::Right, &text);
                }
                continue;
            };
            let b = box_of(kind);
            self.mule.controls.push((kind.label().to_owned(), b));
            let open = self.mule.style.open == Some(kind);
            let shown = choice.shown();
            let many = choice.options.len() > 1;
            if kit::dropdown_box(p, ctx, b, &shown, open, many) {
                self.mule.style.open = (!open).then_some(kind);
                self.mule.style.top = 0;
            }
            if ctx.over(&row) {
                let mut tip = vec![match kind {
                    Kind::Role => "How your mule fights. A mage only casts spells, a fighter only attacks, and a hybrid does both.",
                    Kind::Element => "The damage type your mule uses.",
                }
                .to_owned()];
                tip.extend(choice.note.iter().cloned());
                tip.push(STYLE_HOW.to_owned());
                self.tip = Some((shown, tip));
            }
        }
        let mut y = well.bottom() + 10.0 * k;
        for line in p.wrap(&st.dim, STYLE_HOW, r.w) {
            p.text(&st.dim, r.x, y, &line);
            y += 15.0 * k;
        }
        ctx.input.occluders.truncate(occluders);
        if let Some((kind, names)) = list {
            let at = self.mule.style.get(kind).map_or(0, Choice::at);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let picked =
                kit::dropdown_list(p, ctx, box_of(kind), &names, at, &mut self.mule.style.top);
            if let Some(i) = picked {
                self.mule.style.open = None;
                if i != at {
                    if let Some(command) = self.mule.style.choose(kind, i) {
                        self.mule.say(command);
                    }
                }
            }
        }
    }

    /// The level and the record. Where the next card starts.
    fn fighter_record(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        st: &Styles,
    ) -> f32 {
        let k = p.scale;
        let mark = Mark::Piece("icon.swords");
        titled(p, &st.card, r.x, r.y, mark, "Fighting Mule");
        // While the status is read, the busy mark stands where it will show.
        if self.reading(Ask::MuleStatus) {
            let b = Rect::new(r.right() - 100.0 * k, r.y - 3.0 * k, 100.0 * k, 22.0 * k);
            self.value_busy(p, ctx, &st.dim, b, Align::Right, Ask::MuleStatus);
        }
        let well = Rect::new(r.x, r.y + 24.0 * k, r.w, 146.0 * k);
        kit::well(p, well);
        let status = self.mule.status.clone();
        let s = status.as_ref();
        let number = |n: Option<u32>| n.map_or_else(|| "Not read yet".to_owned(), grouped);
        let worn = s.map_or_else(
            || self.mule.form.as_deref().unwrap_or("Unknown"),
            mule::Status::form_words,
        );
        let marks = self
            .bank
            .balances
            .iter()
            .find(|(n, _)| n.starts_with("Marks of the Hopeslayer"))
            .map_or("Not read yet", |(_, v)| v.as_str());
        let mut rows = vec![
            ("Active Effigy".to_owned(), worn.to_owned()),
            ("Level".to_owned(), number(s.map(|s| s.level))),
        ];
        if let Some((to, next)) = s.and_then(|s| s.to_next.zip(s.next_level)) {
            rows.push((
                format!("XP to Level {next}"),
                crate::ui::panels::dreamweave::abilities::num(to),
            ));
        }
        match s.and_then(|s| s.held) {
            Some(mule::Held::Top) => rows.push(("XP".to_owned(), "Highest level".to_owned())),
            Some(mule::Held::Characters(_)) => {
                rows.push(("XP".to_owned(), "Held by your characters' level".to_owned()));
            }
            None => {}
        }
        rows.push(("Monster Kills".to_owned(), number(s.and_then(|s| s.kills))));
        rows.push(("Duel Wins".to_owned(), number(s.and_then(|s| s.duel_wins))));
        rows.push(("Marks of the Hopeslayer".to_owned(), marks.to_owned()));
        let mut gs = st.text;
        gs.colour = GREEN;
        let x = well.x + 10.0 * k;
        let w = well.w - 20.0 * k;
        let mut y = well.y + 9.0 * k;
        for (label, value) in rows {
            let lw = p.measure(&st.text, &label) + 10.0 * k;
            let shown = p.fit(&gs, &value, w - lw);
            let row = Rect::new(x, y, w, 16.0 * k);
            p.text_in(&st.text, row, Align::Left, &label);
            p.text_in(&gs, row, Align::Right, &shown);
            y += 22.0 * k;
        }
        well.bottom() + 14.0 * k
    }

    /// The mule near the character: its health while selected, and Select and Assess. Where the
    /// next card starts.
    fn fighter_near(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        state: &GameState,
        st: &Styles,
        out: &mut Outcome,
    ) -> f32 {
        let k = p.scale;
        let mark = Mark::Piece("menu.character");
        titled(p, &st.card, r.x, r.y, mark, "Beside You");
        let well = Rect::new(r.x, r.y + 24.0 * k, r.w, 96.0 * k);
        kit::well(p, well);
        let x = well.x + 10.0 * k;
        let w = well.w - 20.0 * k;
        let row = Rect::new(x, well.y + 9.0 * k, w, 16.0 * k);
        let near = fighter(state);
        let selected = state
            .target
            .as_ref()
            .filter(|t| near.is_some_and(|n| n.id == t.id));
        if let Some(n) = near {
            let shown = p.fit(&st.text, &n.name, w * 0.72);
            p.text_in(&st.text, row, Align::Left, &shown);
            let metres = format!("{:.0} m away", hypotf(n.dx, n.dy));
            p.text_in(&st.dim, row, Align::Right, &metres);
        } else if let Some(s) = self.mule.recovering(state.wall) {
            let mut warn = st.text;
            warn.colour = GOLD;
            let text = format!("Your mule is recovering. Summon it again in {}.", left(s));
            p.text_in(&warn, row, Align::Left, &text);
        } else {
            let [first, second] = not_beside(state);
            p.text_in(&st.dim, row, Align::Left, &p.fit(&st.dim, first, w));
            let row = Rect::new(x, row.bottom() + 4.0 * k, w, 16.0 * k);
            p.text_in(&st.dim, row, Align::Left, &p.fit(&st.dim, second, w));
        }
        let health = Rect::new(x, row.bottom() + 8.0 * k, w, 16.0 * k);
        match selected.and_then(|t| t.health) {
            Some(h) => {
                let h = h.clamp(0.0, 1.0);
                let bar = Rect::new(x, health.y + 4.0 * k, w - 54.0 * k, 8.0 * k);
                p.fill(bar, 0xFF0C_1014);
                p.fill(Rect::new(bar.x, bar.y, bar.w * h, bar.h), 0xFFB0_3A32);
                let percent = format!("{:.0}%", h * 100.0);
                p.text_in(&st.text, health, Align::Right, &percent);
            }
            None if near.is_some() => {
                p.text_in(
                    &st.dim,
                    health,
                    Align::Left,
                    "Select your mule to view its health.",
                );
            }
            None => {}
        }
        let bw = 100.0 * k;
        let by = well.bottom() - 34.0 * k;
        let select = Rect::new(x, by, bw, 26.0 * k);
        let can = near.is_some();
        if self.mule_button(p, ctx, select, "Select Mule", "Select", can) {
            out.requests.extend(near.map(|n| UiRequest::Select(n.id)));
        }
        if ctx.over(&select) {
            let tip = "Select your mule to heal or buff it.";
            self.tip = Some(("Select".to_owned(), vec![tip.to_owned()]));
        }
        let assess = Rect::new(select.right() + 8.0 * k, by, bw, 26.0 * k);
        if self.mule_button(p, ctx, assess, "Assess Mule", "Assess", can) {
            out.requests.extend(near.map(|n| UiRequest::Examine(n.id)));
        }
        if ctx.over(&assess) {
            let tip = "View your mule's level, health and attributes.";
            self.tip = Some(("Assess".to_owned(), vec![tip.to_owned()]));
        }
        well.bottom() + 14.0 * k
    }

    /// The duels with other players' mules, and the switch `/mk` gives.
    fn fighter_duels(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        r: Rect,
        wall: u64,
        st: &Styles,
    ) {
        let k = p.scale;
        titled(p, &st.card, r.x, r.y, Mark::Piece("icon.players"), "Duels");
        let well = Rect::new(r.x, r.y + 24.0 * k, r.w, 74.0 * k);
        kit::well(p, well);
        let x = well.x + 10.0 * k;
        let w = well.w - 20.0 * k;
        let row = Rect::new(x, well.y + 9.0 * k, w, 16.0 * k);
        p.text_in(&st.text, row, Align::Left, "Duel Other Mules");
        let duels = self.mule.duels;
        let off = duels.and_then(|d| d.off_for(wall));
        let mut vs = st.text;
        let value = match (off, duels) {
            (Some(s), _) => {
                vs.colour = RED;
                format!("Disabled for {}", left(s))
            }
            (None, Some(_)) => {
                vs.colour = GREEN;
                "On".to_owned()
            }
            // Nothing told of them: they start on.
            (None, None) => {
                vs.colour = GREEN;
                "On by default".to_owned()
            }
        };
        p.text_in(&vs, row, Align::Right, &value);
        let b = Rect::new(x, well.bottom() - 34.0 * k, 100.0 * k, 26.0 * k);
        let (label, command, can, tip) = if off.is_some() {
            let tip = "Resume duels with other players' mules.";
            ("Turn On", "/mk on", true, tip)
        } else {
            let can = duels.is_some_and(|d| d.may_turn_off(wall));
            let tip = if can {
                "Suspend duels for the remainder of the hour after your mule's loss."
            } else {
                "You can disable duels only during the hour after another mule defeats yours."
            };
            ("Turn Off", "/mk off", can, tip)
        };
        if self.mule_button(p, ctx, b, label, label, can) {
            self.mule.say(command.to_owned());
        }
        if ctx.over(&b) {
            self.tip = Some((label.to_owned(), vec![tip.to_owned()]));
        }
        let mut y = well.bottom() + 10.0 * k;
        for line in p.wrap(&st.dim, DUELS_HOW, r.w) {
            p.text(&st.dim, r.x, y, &line);
            y += 15.0 * k;
        }
    }
}
