//! The Experience Tracker on the HUD, under the Quest Tracker: the session's experience and
//! luminance per hour, the last five minutes, kills, experience per kill, the time to the next
//! level and deaths, from [`crate::ui::session_rates`]. Reset starts the session over, and a right
//! click opens a menu that resets it, hides or shows each row, or turns the tracker off.

use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::session_rates::{self, short, span, Rates, SessionRates};
use crate::ui::Outcome;

use super::{WindowId, Windows};

/// The settings file's keys: whether the tracker shows, and the rows hidden.
pub const ON_KEY: &str = "experience-tracker";
pub const HIDDEN_KEY: &str = "experience-tracker-hidden";

/// What the HUD Layout window calls the panel.
pub const TITLE: &str = "Experience Tracker";

/// The panel's width and a row's height, in layout units.
const WIDTH: f32 = 250.0;
const ROW: f32 = 20.0;
/// Where the first line stands under the card's top, under its title.
const TOP: f32 = super::tracker::CARD_HEAD;

/// The rows, by key, with their names and what each means.
pub const ROWS: [(&str, &str, &str); 9] = [
    ("rate", "XP per hour", "All the experience this session, per hour."),
    ("recent", "XP, last 5 minutes", "The experience of the last five minutes. It shows quickly whether a spot is still good."),
    ("session", "XP this session", "All the experience since you came into the world or pressed Reset."),
    ("level", "Level in", "How long the next level takes at this session's rate."),
    ("kills", "Kills", "The creatures you killed, and how many an hour."),
    ("per-kill", "XP per kill", "The experience your own kills gave, on average."),
    ("luminance", "Luminance per hour", "The luminance you earned this session, per hour."),
    ("shared", "Shared and passed up", "XP from sources other than your kills, including fellowship XP, allegiance pass-up and quests."),
    ("deaths", "Deaths", "How many times you died this session."),
];

/// The tracker's settings mirrored from the options, its numbers and its menu.
#[derive(Debug, Default)]
pub struct XpTracker {
    pub on: bool,
    pub hidden: Vec<String>,
    pub rates: SessionRates,
    menu: bool,
    menu_top: usize,
    /// The heading the open menu hangs from, and each row the menu hides or shows.
    menu_under: Option<(Rect, Vec<(&'static str, String)>)>,
    /// What the heading drew this frame and where: the title and Reset; and the session's length
    /// on its line under it.
    pub head: Vec<(String, Rect)>,
    pub length: Option<(String, Rect)>,
}

/// The row keys a settings value hides.
#[must_use]
pub fn hidden_rows(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|k| ROWS.iter().any(|(key, _, _)| key == k))
        .map(str::to_owned)
        .collect()
}

/// One row as drawn: its key, its name, its value and the value's colour (`None` for plain).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub key: &'static str,
    pub name: String,
    pub value: String,
    pub colour: Option<u32>,
}

/// The rows for `r`, every one the character's world and numbers have, hidden ones too.
#[must_use]
pub fn lines(r: &Rates, state: &GameState, luminance: bool) -> Vec<Line> {
    const GOLD: u32 = 0xFFFF_CF6A;
    const BLUE: u32 = 0xFFA0_C8FF;
    const RED: u32 = 0xFFF0_786A;
    let dim = Some(0xFFC8_C4BA);
    let mut out = Vec::new();
    let mut push = |key: &'static str, name: String, value: String, colour: Option<u32>| {
        out.push(Line {
            key,
            name,
            value,
            colour,
        });
    };
    let rate = |n: Option<f64>| n.map_or(("Counting".to_owned(), dim), |n| (short(n), Some(GOLD)));
    let (v, c) = rate(r.xp_per_hour);
    push("rate", "XP per hour".into(), v, c);
    push(
        "recent",
        "XP, last 5 minutes".into(),
        short_u(r.xp_recent),
        Some(GOLD),
    );
    push(
        "session",
        "XP this session".into(),
        short_u(r.xp),
        Some(GOLD),
    );
    if !state.xp_capped {
        let name = format!("Level {} in", state.level + 1);
        match r.level_in {
            Some(t) => push("level", name, span(t), None),
            None => push("level", name, "Counting".into(), dim),
        }
    }
    let kills = match r.kills_per_hour {
        Some(h) if r.kills > 0 => format!("{} ({} an hour)", r.kills, short(h)),
        _ => r.kills.to_string(),
    };
    push("kills", "Kills".into(), kills, None);
    match r.xp_per_kill {
        Some(x) => push("per-kill", "XP per kill".into(), short_u(x), None),
        None => push("per-kill", "XP per kill".into(), "None yet".into(), dim),
    }
    if luminance && r.luminance > 0 {
        let (v, _) = rate(r.luminance_per_hour);
        push("luminance", "Luminance per hour".into(), v, Some(BLUE));
    }
    push(
        "shared",
        "Shared and passed up".into(),
        short_u(r.shared_xp),
        None,
    );
    push(
        "deaths",
        "Deaths".into(),
        r.deaths.to_string(),
        (r.deaths > 0).then_some(RED),
    );
    out
}

#[allow(clippy::cast_precision_loss)]
fn short_u(n: u64) -> String {
    short(n as f64)
}

impl Windows {
    /// Follow the session at `now` with this frame's kill lines; the kills whose experience came.
    pub fn follow_rates(&mut self, state: &GameState, now: f64) -> Vec<(String, u64)> {
        let kills: Vec<String> = crate::ui::combat_numbers::frame_lines(state)
            .iter()
            .filter_map(|l| crate::ui::combat_numbers::killed(l.chat_type, &l.text))
            .map(|k| k.name)
            .collect();
        self.xp_tracker.rates.follow(state, now, &kills)
    }

    /// The session's numbers now, when the world allows them.
    #[must_use]
    pub fn session_rates(&self, state: &GameState, now: f64) -> Option<Rates> {
        state
            .allows_feature(session_rates::FEATURE)
            .then(|| self.xp_tracker.rates.rates(state, now))
    }

    /// Where the tracker stands unless the HUD layout moves it: under the Quest Tracker, or where
    /// that stands when it shows nothing.
    fn xp_tracker_origin(&self, p: &Painter<'_>) -> (f32, f32) {
        let k = p.scale;
        let (x, y) = super::tracker::panel_origin(k, p.screen);
        (x, self.tracker_bottom.map_or(y, |b| b + 8.0 * k))
    }

    /// The tracker on the HUD. Returns the tooltip asked for.
    pub fn experience_tracker(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
    ) -> Option<(String, Vec<String>)> {
        let k = p.scale;
        self.xp_tracker.menu_under = None;
        let (x, y) = self.xp_tracker_origin(p);
        let shown =
            self.xp_tracker.on && state.in_world && state.allows_feature(session_rates::FEATURE);
        if !shown {
            self.xp_tracker.menu = false;
            if self.is_open(WindowId::Layout) && state.allows_feature(session_rates::FEATURE) {
                let r = Rect::new(x, y, WIDTH * k, 30.0 * k);
                crate::ui::layout::stand_in(p, r);
                self.tracker_bottom = Some(r.bottom());
            }
            return None;
        }
        let rates = self.xp_tracker.rates.rates(state, ctx.time);
        let luminance = self.world.features.is_none_or(|f| f.luminance);
        let all = lines(&rates, state, luminance);
        let rows: Vec<&Line> = all
            .iter()
            .filter(|l| !self.xp_tracker.hidden.iter().any(|h| h == l.key))
            .collect();
        let text = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let dim = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        #[allow(clippy::cast_precision_loss)]
        let h = (TOP + ROW * (rows.len() + 1) as f32 + 9.0) * k;
        let ground = Rect::new(x, y, WIDTH * k, h);
        kit::card(p, ground);
        self.tracker_bottom = Some(ground.bottom());
        let (head, tw) = super::tracker::card_title(p, ctx, ground, TITLE);
        // Reset at the heading's right.
        let reset_style = TextStyle::new(Family::Body, 12.0, 0xFFE2_C48C).edge(ctx.colours.edge());
        let rw = p.measure(&reset_style, "Reset");
        let reset = Rect::new(head.right() - rw, head.y + 2.0 * k, rw, 18.0 * k);
        p.text_in(&reset_style, reset, Align::Left, "Reset");
        p.fill(
            Rect::new(reset.x, reset.bottom() - 2.0 * k, reset.w, 1.0 * k),
            0xFFE2_C48C,
        );
        self.xp_tracker.head = vec![
            (TITLE.to_owned(), Rect::new(head.x, head.y, tw, head.h)),
            ("Reset".to_owned(), reset),
        ];
        // The session's length on its own line under the heading, which leaves the title whole.
        let elapsed = if rates.elapsed < 60.0 {
            "Just started".to_owned()
        } else {
            span(rates.elapsed)
        };
        let line = Rect::new(x + 6.0 * k, y + TOP * k, ground.w - 12.0 * k, ROW * k);
        let ew = p.measure(&dim, &elapsed);
        let value = Rect::new(line.right() - ew - 6.0 * k, line.y, ew, line.h);
        p.text_in(&dim, value, Align::Left, &elapsed);
        p.text_in(
            &dim,
            Rect::new(
                line.x + 6.0 * k,
                line.y,
                value.x - line.x - 18.0 * k,
                line.h,
            ),
            Align::Left,
            "Session length",
        );
        self.xp_tracker.length = Some((elapsed, value));
        let mut tip = None;
        if ctx.over(&reset) {
            tip = Some((
                "Reset".to_owned(),
                vec![
                    "Starts the session's numbers over. Reset once you are at your hunting spot."
                        .to_owned(),
                ],
            ));
        }
        let menu_open = self.xp_tracker.menu;
        if !menu_open && ctx.over(&reset) && ctx.input.clicked(&reset) {
            self.xp_tracker.rates.reset(ctx.time);
        }
        for (i, line) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::new(
                x + 6.0 * k,
                y + (TOP + ROW * (i + 1) as f32) * k,
                ground.w - 12.0 * k,
                ROW * k,
            );
            let style = line.colour.map_or(text, |c| {
                TextStyle::new(Family::Body, 13.0, c).edge(ctx.colours.edge())
            });
            let vw = p.measure(&style, &line.value);
            p.text_in(
                &style,
                Rect::new(r.right() - vw - 6.0 * k, r.y, vw, r.h),
                Align::Left,
                &line.value,
            );
            p.text_in(
                &text,
                Rect::new(r.x + 6.0 * k, r.y, r.w - vw - 18.0 * k, r.h),
                Align::Left,
                &line.name,
            );
            if !menu_open && ctx.over(&r) {
                if let Some((_, _, means)) = ROWS.iter().find(|(key, _, _)| *key == line.key) {
                    tip = Some((
                        line.name.clone(),
                        vec![
                            (*means).to_owned(),
                            "Right-click for the tracker's menu.".to_owned(),
                        ],
                    ));
                }
            }
        }
        if !menu_open && ctx.input.right_clicked(&ground) {
            self.xp_tracker.menu = true;
            self.xp_tracker.menu_top = 0;
        }
        if ctx.over(&ground) && (ctx.input.pressed[0] || ctx.input.pressed[1]) {
            ctx.input.captured = true;
        }
        if self.xp_tracker.menu {
            let rows = all.into_iter().map(|l| (l.key, l.name)).collect();
            self.xp_tracker.menu_under = Some((head, rows));
        }
        tip
    }

    /// The heading the tracker's open menu hangs from, as the tracker drew it.
    #[must_use]
    pub fn xp_tracker_menu_under(&self) -> Option<Rect> {
        self.xp_tracker.menu_under.as_ref().map(|(r, _)| *r)
    }

    /// The tracker's menu, hung from `anchor` where the HUD layout put it: Reset, a Hide or Show
    /// for each row, and Turn Off the Tracker.
    pub fn xp_tracker_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        anchor: Rect,
        out: &mut Outcome,
    ) {
        let Some((_, all)) = self.xp_tracker.menu_under.take() else {
            return;
        };
        let mut names = vec!["Reset".to_owned()];
        for (key, name) in &all {
            let hidden = self.xp_tracker.hidden.iter().any(|h| h == key);
            let verb = if hidden { "Show" } else { "Hide" };
            names.push(format!("{verb} {name}"));
        }
        names.push("Turn Off the Tracker".to_owned());
        if kit::dropdown_dismissed(p, ctx, anchor, names.len()) {
            self.xp_tracker.menu = false;
            return;
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let Some(i) = kit::dropdown_list(
            p,
            ctx,
            anchor,
            &refs,
            usize::MAX,
            &mut self.xp_tracker.menu_top,
        ) else {
            return;
        };
        self.xp_tracker.menu = false;
        if i == 0 {
            self.xp_tracker.rates.reset(ctx.time);
        } else if i == names.len() - 1 {
            out.settings.push((ON_KEY.into(), "false".into()));
        } else if let Some((key, _)) = all.get(i - 1) {
            let mut hidden = self.xp_tracker.hidden.clone();
            if let Some(at) = hidden.iter().position(|h| h == key) {
                hidden.remove(at);
            } else {
                hidden.push((*key).to_owned());
            }
            out.settings.push((HIDDEN_KEY.into(), hidden.join(",")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_rows_keep_only_the_tracker_s_own_keys() {
        assert_eq!(hidden_rows("kills, shared,,nonsense"), ["kills", "shared"]);
        assert!(hidden_rows("").is_empty());
    }

    #[test]
    fn luminance_shows_only_where_the_world_has_it_and_some_was_earned() {
        let state = GameState {
            level: 60,
            ..GameState::default()
        };
        let r = Rates {
            luminance: 500,
            luminance_per_hour: Some(30_000.0),
            ..Rates::default()
        };
        let keys = |l: Vec<Line>| l.iter().map(|l| l.key).collect::<Vec<_>>();
        assert!(keys(lines(&r, &state, true)).contains(&"luminance"));
        assert!(!keys(lines(&r, &state, false)).contains(&"luminance"));
        let none = Rates::default();
        assert!(!keys(lines(&none, &state, true)).contains(&"luminance"));
        let level = lines(&none, &state, true);
        let row = level
            .iter()
            .find(|l| l.key == "level")
            .map(|l| l.name.as_str());
        assert_eq!(row, Some("Level 61 in"));
    }
}
