//! The Buff Others page under its row in the Automation window: where it takes requests and its
//! buttons, the line with each player's place, the components with how many players they last,
//! the restock line, the profiles, the fair-turn rules, the Low-Power switch and the owner's
//! report. The run controller fills [`BuffOthersView`]; the page's controls go back as
//! [`AutomationRequest`]s.

use super::automation::{
    AutomationRequest, BuffOthersAsk, RunState, AT, LOW_POWER_NOTE, LOW_POWER_TIP, OK,
};
use super::Windows;
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use pyreal_plugin_api::BotFeature;

/// One player in the line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineRow {
    /// 0 for the one being buffed.
    pub place: usize,
    pub name: String,
    pub profile: String,
    /// "casting 6 of 14", "about 1 minute".
    pub status: String,
}

/// One component the profiles use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComponentLine {
    pub name: String,
    pub carried: u32,
    /// "enough for about 5 players".
    pub lasts: String,
    pub low: bool,
    pub out: bool,
}

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuffOthersView {
    /// Its switch: Pause and Stop show only while it is on.
    pub on: bool,
    pub headline: String,
    pub taking: bool,
    pub line: Vec<LineRow>,
    pub components: Vec<ComponentLine>,
    pub restock: String,
    /// Each profile and how many of its spells the character casts.
    pub profiles: Vec<(String, u32)>,
    pub cooldown_minutes: u32,
    pub line_max: u32,
    pub friends_first: bool,
    /// How often it advertises, in minutes, and the advert's own words (empty: from the
    /// profiles).
    pub advertise_minutes: u32,
    pub advert: String,
    /// The owner's report in sentences.
    pub report: Vec<String>,
    /// A Claude key is kept, for the AI row's button.
    pub ai_key: bool,
}

/// The cooldowns the page offers, in minutes.
pub const COOLDOWNS: [u32; 8] = [0, 2, 5, 10, 15, 20, 30, 60];
/// The longest lines the page offers.
pub const LINE_MAXES: [u32; 9] = [2, 3, 4, 5, 6, 8, 10, 12, 15];
/// The advert intervals the page offers, in minutes: never under five.
pub const ADVERTS: [u32; 8] = [5, 10, 15, 20, 30, 45, 60, 120];
/// Profiles the page's box shows at once; the rest scroll.
pub const PROFILES_SHOWN: usize = 5;
/// The text box id the advert's words take the keyboard under.
pub const ADVERT_FIELD: u32 = 1230;
/// The advert box's words while it is empty.
pub const ADVERT_HINT: &str = "From the profiles";
/// The longest advert the box takes.
pub const ADVERT_MAX: usize = 300;

/// A cooldown as the picker says it.
#[must_use]
pub fn cooldown_words(m: u32) -> String {
    match m {
        0 => "no wait".to_owned(),
        1 => "minute".to_owned(),
        _ => format!("{m} minutes"),
    }
}

/// The page's tooltips.
pub const SET_POST_TIP: &str =
    "Buff Others takes requests where you stand now and walks back here after it moves.";
pub const FRIENDS_FIRST: &str = "Friends go ahead of other players.";
pub const LOW_POWER_HERE: &str = "Low-Power Mode while this window is in the background.";

impl Windows {
    /// The page from `top`, `width` wide, inside the visible `area`. Its height.
    #[allow(clippy::too_many_lines)]
    pub(super) fn buff_others_page(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        left: f32,
        top: f32,
        width: f32,
        area: Rect,
    ) -> f32 {
        let Some(v) = self.automation.view.buff_others.clone() else {
            return 0.0;
        };
        let k = p.scale;
        let body = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let head =
            TextStyle::new(Family::Body, 13.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let seen = |r: &Rect| r.y >= area.y - 1.0 && r.bottom() <= area.bottom() + 1.0;
        let mut y = top + 6.0 * k;
        // The headline and its buttons.
        let paused = self.automation.view.run == RunState::Paused;
        let labels: &[&str] = if v.on {
            &[
                "Set Post Here",
                if paused { "Resume" } else { "Pause" },
                "Stop",
            ]
        } else {
            &["Set Post Here"]
        };
        let mut bx = left + width;
        let mut buttons = Vec::new();
        for l in labels.iter().rev() {
            let w = kit::button_label_width(p, l) + 20.0 * k;
            bx -= w;
            buttons.push((*l, Rect::new(bx, y, w, 22.0 * k)));
            bx -= 6.0 * k;
        }
        buttons.reverse();
        let dot = Rect::new(left, y + 7.0 * k, 8.0 * k, 8.0 * k);
        kit::pill(p, dot, if v.taking { OK } else { AT });
        let text_w = bx - left - 16.0 * k;
        let style = if v.taking { body } else { body.colour(AT) };
        let mut hy = y + 3.0 * k;
        for l in p.wrap(&style, &v.headline, text_w) {
            p.text(&style, left + 14.0 * k, hy, &l);
            hy += 17.0 * k;
        }
        self.automation.texts.push(v.headline.clone());
        for (label, r) in &buttons {
            self.automation
                .controls
                .push((format!("buff others {label}"), *r));
            self.automation.texts.push((*label).to_owned());
            let shown = seen(r);
            if kit::button(p, ctx, *r, label, shown) && shown {
                let req = match *label {
                    "Set Post Here" => AutomationRequest::BuffOthers(BuffOthersAsk::SetPostHere),
                    "Pause" => AutomationRequest::Pause,
                    "Resume" => AutomationRequest::Resume,
                    _ => AutomationRequest::Switch {
                        feature: BotFeature::BuffBot,
                        on: false,
                    },
                };
                self.automation.request(req);
            }
            if shown && *label == "Set Post Here" && ctx.input.hover(r) {
                self.tip = Some(((*label).to_owned(), vec![SET_POST_TIP.to_owned()]));
                self.automation.texts.push(SET_POST_TIP.to_owned());
            }
            if !shown {
                ctx.input.nav.note_hidden(*r);
            }
        }
        y = hy.max(y + 26.0 * k) + 6.0 * k;
        // Two columns.
        let gap = 16.0 * k;
        let col = (width - gap) / 2.0;
        let (lx, rx) = (left, left + col + gap);
        let row_h = 18.0 * k;
        // Left: the line, the components, the restock line.
        let mut ly = y;
        p.text(&head, lx, ly, "In Line");
        self.automation.texts.push("In Line".into());
        ly += 20.0 * k;
        if v.line.is_empty() {
            let none = "No one is waiting.";
            p.text(&small, lx, ly, none);
            self.automation.texts.push(none.into());
            ly += row_h;
        }
        for r in &v.line {
            let place = if r.place == 0 {
                "now".to_owned()
            } else {
                r.place.to_string()
            };
            let st = if r.place == 0 { body.colour(OK) } else { body };
            p.text(&small, lx, ly + 1.0 * k, &place);
            let who = format!("{} ({})", r.name, r.profile);
            p.text(&st, lx + 34.0 * k, ly, &who);
            let sw = p.measure(&small, &r.status);
            p.text(&small, lx + col - sw, ly + 1.0 * k, &r.status);
            for t in [place, who, r.status.clone()] {
                self.automation.texts.push(t);
            }
            ly += row_h;
        }
        ly += 8.0 * k;
        p.text(&head, lx, ly, "Components");
        self.automation.texts.push("Components".into());
        ly += 20.0 * k;
        if v.components.is_empty() {
            let none = "This world doesn't ask for components.";
            p.text(&small, lx, ly, none);
            self.automation.texts.push(none.into());
            ly += row_h;
        }
        for c in &v.components {
            let st = if c.out {
                small.colour(0xFFE0_6A58)
            } else if c.low {
                small.colour(AT)
            } else {
                small
            };
            p.text(&body, lx, ly, &c.name);
            let n = c.carried.to_string();
            let name_w = p.measure(&body, &c.name);
            p.text(&small, lx + name_w + 8.0 * k, ly + 1.0 * k, &n);
            // "enough for about 5 players" reads as "about 5 players" beside the count.
            let short = c.lasts.strip_prefix("enough for ").unwrap_or(&c.lasts);
            let lw = p.measure(&st, short);
            p.text(&st, lx + col - lw, ly + 1.0 * k, short);
            self.automation.texts.push(c.name.clone());
            self.automation.texts.push(n);
            self.automation.texts.push(c.lasts.clone());
            if c.low || c.out {
                self.automation
                    .doing_colours
                    .push((c.lasts.clone(), if c.out { 0xFFE0_6A58 } else { AT }));
            }
            ly += row_h;
        }
        ly += 2.0 * k;
        for l in p.wrap(&small, &v.restock, col) {
            p.text(&small, lx, ly, &l);
            ly += 16.0 * k;
        }
        self.automation.texts.push(v.restock.clone());
        // Advertising: how often, and in whose words.
        let pick_w = (170.0 * k).min(col);
        ly += 10.0 * k;
        p.text(&head, lx, ly, "Advertising");
        self.automation.texts.push("Advertising".into());
        ly += 22.0 * k;
        let label = "Says that it buffs every";
        p.text(&small, lx, ly, label);
        ly += 18.0 * k;
        self.automation.texts.push(label.into());
        let names: Vec<String> = ADVERTS.iter().map(|m| cooldown_words(*m)).collect();
        let at = ADVERTS
            .iter()
            .position(|m| *m >= v.advertise_minutes)
            .unwrap_or(ADVERTS.len() - 1);
        let r = Rect::new(lx, ly, pick_w, 22.0 * k);
        self.automation.controls.push(("advert interval".into(), r));
        self.automation.texts.push(names[at].clone());
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if seen(&r) {
            if let Some(i) = kit::stepper(p, ctx, r, &refs, at) {
                self.automation.request(AutomationRequest::BuffOthers(
                    BuffOthersAsk::AdvertiseMinutes(ADVERTS[i]),
                ));
                if let Some(b) = self.automation.view.buff_others.as_mut() {
                    b.advertise_minutes = ADVERTS[i];
                }
            }
        } else {
            ctx.input.nav.note_hidden(r);
        }
        ly += 28.0 * k;
        let label = "The advert's words";
        p.text(&small, lx, ly, label);
        ly += 18.0 * k;
        self.automation.texts.push(label.into());
        let r = Rect::new(lx, ly, col, 22.0 * k);
        self.automation.controls.push(("advert words".into(), r));
        if seen(&r) {
            let had = self.typing_field == ADVERT_FIELD;
            let mut text = self
                .automation
                .advert_typed
                .take()
                .unwrap_or_else(|| v.advert.clone());
            let entered = kit::text_box_holding(
                p,
                ctx,
                r,
                &mut text,
                &mut self.typing_field,
                ADVERT_FIELD,
                Align::Left,
                ADVERT_MAX,
            );
            let has = self.typing_field == ADVERT_FIELD;
            if entered || (had && !has) {
                if entered {
                    self.typing_field = 0;
                }
                let words = text.trim().to_owned();
                if words != v.advert {
                    self.automation
                        .request(AutomationRequest::BuffOthers(BuffOthersAsk::Advert(
                            words.clone(),
                        )));
                    if let Some(b) = self.automation.view.buff_others.as_mut() {
                        b.advert = words;
                    }
                }
            } else if has {
                self.automation.advert_typed = Some(text.clone());
            }
            if text.is_empty() && self.typing_field != ADVERT_FIELD {
                p.text_in(&small, r.offset(8.0 * k, 0.0), Align::Left, ADVERT_HINT);
                self.automation.texts.push(ADVERT_HINT.into());
            } else {
                self.automation.texts.push(text);
            }
        } else {
            ctx.input.nav.note_hidden(r);
        }
        ly += 30.0 * k;
        // Right: the profiles, the fair-turn rules, Low-Power.
        let mut ry = y;
        p.text(&head, rx, ry, "Profiles");
        self.automation.texts.push("Profiles".into());
        ry += 20.0 * k;
        // A box of a few rows; the rest scroll inside it, so the page doesn't.
        #[allow(clippy::cast_precision_loss)]
        let rows = PROFILES_SHOWN.min(v.profiles.len().max(1)) as f32;
        // The window's list ground, padded as its other lists are, holding whole rows exactly.
        let pad = kit::well_rim(p) + 2.0 * k;
        let boxr = Rect::new(rx, ry, col, rows * row_h + 2.0 * pad);
        kit::well(p, boxr);
        let inner = boxr.inset(pad);
        #[allow(clippy::cast_precision_loss)]
        let content = v.profiles.len() as f32 * row_h;
        self.automation.controls.push(("profiles box".into(), boxr));
        let offset = if seen(&boxr) {
            kit::scroll(p, ctx, inner, content, &mut self.automation.profiles_scroll)
        } else {
            ctx.input.nav.note_hidden(boxr);
            self.automation.profiles_scroll
        };
        // Whole rows only: the offset falls on a row's top.
        let offset = (offset / row_h).round() * row_h;
        self.automation.profiles_scroll = offset;
        let bar = if content > inner.h {
            kit::scrollbar_width(p).map_or(6.0 * k, |w| (w + 4.0) * k)
        } else {
            0.0
        };
        p.list.push_clip(inner);
        for (i, (name, n)) in v.profiles.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = inner.y - offset + i as f32 * row_h;
            if y < inner.y - 0.5 || y + row_h > inner.bottom() + 0.5 {
                continue;
            }
            let rr = Rect::new(inner.x + 6.0 * k, y, inner.w - 6.0 * k, row_h);
            p.text_in(&body, rr, Align::Left, name);
            let spells = match n {
                0 => "none it can cast".to_owned(),
                1 => "1 spell".to_owned(),
                _ => format!("{n} spells"),
            };
            let sr = Rect::new(inner.x, y, inner.w - bar - 6.0 * k, row_h);
            p.text_in(&small, sr, Align::Right, &spells);
            self.automation.texts.push(name.clone());
            self.automation.texts.push(spells);
        }
        p.list.pop_clip();
        ry = boxr.bottom() + 8.0 * k;
        p.text(&head, rx, ry, "Fair Turns");
        self.automation.texts.push("Fair Turns".into());
        ry += 22.0 * k;
        let pick_w = (170.0 * k).min(col);
        // The cooldown.
        let label = "One request per player every";
        p.text(&small, rx, ry, label);
        ry += 18.0 * k;
        self.automation.texts.push(label.into());
        let names: Vec<String> = COOLDOWNS.iter().map(|m| cooldown_words(*m)).collect();
        let at = COOLDOWNS
            .iter()
            .position(|m| *m >= v.cooldown_minutes)
            .unwrap_or(COOLDOWNS.len() - 1);
        let r = Rect::new(rx, ry, pick_w, 22.0 * k);
        self.automation.controls.push(("cooldown".into(), r));
        self.automation.texts.push(names[at].clone());
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if seen(&r) {
            if let Some(i) = kit::stepper(p, ctx, r, &refs, at) {
                self.automation
                    .request(AutomationRequest::BuffOthers(BuffOthersAsk::Cooldown(
                        COOLDOWNS[i],
                    )));
                if let Some(b) = self.automation.view.buff_others.as_mut() {
                    b.cooldown_minutes = COOLDOWNS[i];
                }
            }
        }
        ry += 28.0 * k;
        // The longest line.
        let label = "The line holds at most";
        p.text(&small, rx, ry, label);
        ry += 18.0 * k;
        self.automation.texts.push(label.into());
        let names: Vec<String> = LINE_MAXES.iter().map(u32::to_string).collect();
        let at = LINE_MAXES
            .iter()
            .position(|m| *m >= v.line_max)
            .unwrap_or(LINE_MAXES.len() - 1);
        let r = Rect::new(rx, ry, pick_w, 22.0 * k);
        self.automation.controls.push(("line max".into(), r));
        self.automation.texts.push(names[at].clone());
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if seen(&r) {
            if let Some(i) = kit::stepper(p, ctx, r, &refs, at) {
                self.automation
                    .request(AutomationRequest::BuffOthers(BuffOthersAsk::LineMax(
                        LINE_MAXES[i],
                    )));
                if let Some(b) = self.automation.view.buff_others.as_mut() {
                    b.line_max = LINE_MAXES[i];
                }
            }
        }
        ry += 30.0 * k;
        // Friends first, and Low-Power.
        for (label, on, name) in [
            (FRIENDS_FIRST, v.friends_first, "friends first"),
            (
                LOW_POWER_HERE,
                self.automation.low_power_switch,
                "low-power switch",
            ),
        ] {
            let cb = Rect::new(rx, ry, 20.0 * k, 18.0 * k);
            self.automation.controls.push((name.into(), cb));
            self.automation.texts.push(label.into());
            let mut ty = ry + 1.0 * k;
            for l in p.wrap(&small, label, col - 28.0 * k) {
                p.text(&small, rx + 28.0 * k, ty, &l);
                ty += 16.0 * k;
            }
            if seen(&cb) {
                if let Some(now) = kit::checkbox(p, ctx, cb, on) {
                    if name == "friends first" {
                        self.automation.request(AutomationRequest::BuffOthers(
                            BuffOthersAsk::FriendsFirst(now),
                        ));
                        if let Some(b) = self.automation.view.buff_others.as_mut() {
                            b.friends_first = now;
                        }
                    } else {
                        self.automation.set_low_power_switch(now);
                    }
                }
                if name == "low-power switch" && ctx.input.hover(&cb) {
                    self.tip = Some((
                        LOW_POWER_HERE.to_owned(),
                        vec![LOW_POWER_NOTE.to_owned(), LOW_POWER_TIP.to_owned()],
                    ));
                }
            } else {
                ctx.input.nav.note_hidden(cb);
            }
            ry = ty.max(ry + 22.0 * k) + 4.0 * k;
        }
        // The owner's report, across the page.
        let mut y = ly.max(ry) + 6.0 * k;
        // The report's sentences in the info icon's tooltip beside its heading.
        let hw = p.text(&head, left, y, "Report");
        self.automation.texts.push("Report".into());
        if seen(&Rect::new(left, y, hw, 20.0 * k)) {
            self.info_icon(
                p,
                ctx,
                left + hw + 6.0 * k,
                y + 3.0 * k,
                "Buff Others Report",
                &v.report,
            );
        }
        y += 20.0 * k;
        self.automation
            .row_details
            .push(("Buff Others Report".into(), v.report.clone()));
        y + 8.0 * k - top
    }
}
