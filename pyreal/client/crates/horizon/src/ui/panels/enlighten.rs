//! The enlightenment planner: what the character still needs before the Font of Enlightenment
//! and Rebirth takes them, and what enlightening gives, takes and leaves. It plans and never
//! acts. Enlightenment came with the Spring 2014 patch, so only a world with luminance has it, and
//! a world may turn the planner off (`enlightenment_calculator`). It is not offered on a server
//! without enlightenment, as DreamWeave has been since August 2026.
//!
//! The needs are the server's own checks: level 275, the luminance auras but the two skill credit
//! ones at full rank (65 ranks), Master of a society, 25 free slots in the main pack, and fewer
//! than five enlightenments. A server Pyreal knows asks for its own
//! ([`pyreal_client_runtime::known_servers::Enlightenment`]).

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use pyreal_client_runtime::known_servers::{Enlightenment, FreeSlots};

/// The world policy's key for the planner.
pub const FEATURE: &str = "enlightenment_calculator";

/// The last level of the game's own experience table, and the experience it takes to reach it.
const LEVEL: u32 = 275;
pub const LEVEL_XP: u64 = 191_226_310_247;

/// The luminance auras the server counts, and the ranks they make at full: every aura but the two
/// that give skill credits.
pub const AURAS: [u32; 11] = [333, 334, 335, 336, 338, 339, 340, 342, 343, 344, 365];
pub const AURA_RANKS: i32 = 65;

/// A society rank of Master.
pub const MASTER: i32 = 1001;

/// The societies, in the order of [`pyreal_client_contract::view::CharacterInfo::society_ranks`].
pub const SOCIETIES: [&str; 3] = ["Celestial Hand", "Eldrytch Web", "Radiant Blood"];

/// The title each of the first enlightenments earns, the first first.
pub const TITLES: [&str; 5] = [
    "Awakened",
    "Enlightened",
    "Illuminated",
    "Transcended",
    "Cosmic Conscious",
];

/// One need: whether it is met, what it is, and how the character stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub met: bool,
    pub what: String,
    pub stands: String,
}

/// What the server's enlightenment asks; `None` on a server without it.
fn rules(state: &GameState) -> Option<&'static Enlightenment> {
    state.server_facts().enlightenment.as_ref()
}

/// How many times the character has enlightened.
pub(super) fn times(state: &GameState, rules: &Enlightenment) -> u32 {
    rules.times(
        state
            .character_info
            .as_ref()
            .and_then(|c| c.enlightenment)
            .unwrap_or(0),
    )
}

/// Whether the character has enlightened as often as the server allows.
fn at_most(done: u32, rules: &Enlightenment) -> bool {
    rules.most.is_some_and(|m| done >= m)
}

/// The experience it takes to reach `level`, where the server's chart is known.
fn experience_for(state: &GameState, level: u32) -> Option<u64> {
    if level == LEVEL {
        return Some(LEVEL_XP);
    }
    let at = usize::try_from(level).ok()?;
    let chart = state.server_facts().levels?.extend(&state.level_totals, at);
    chart.get(at).copied()
}

/// The needs for the next enlightenment, as the character stands.
pub(super) fn needs(state: &GameState, rules: &Enlightenment) -> Vec<Need> {
    let info = state.character_info.as_ref();
    let done = times(state, rules);
    let next = done.saturating_add(1);
    let level = state.level;
    let asked = rules.level_after(done);
    let mut needs = vec![Need {
        met: level >= asked,
        what: format!("Level {asked}"),
        stands: match experience_for(state, asked) {
            Some(xp) if level < asked => format!(
                "Level {level}. {} XP to go.",
                crate::ui::hud::grouped(xp.saturating_sub(state.total_xp))
            ),
            _ => format!("Level {level}"),
        },
    }];
    if rules.auras_from.is_some_and(|from| next >= from) {
        let ranks: i32 = info.map_or(0, |c| {
            AURAS
                .iter()
                .map(|id| c.aug_ints.get(id).copied().unwrap_or(0).max(0))
                .sum()
        });
        needs.push(Need {
            met: ranks >= AURA_RANKS,
            what: "Every luminance aura but the skill credit ones".to_owned(),
            stands: if ranks >= AURA_RANKS {
                "Done".to_owned()
            } else {
                format!("{ranks} of {AURA_RANKS} ranks")
            },
        });
    }
    if rules.society_from.is_some_and(|from| next >= from) {
        let society_ranks = info.map_or([0; 3], |c| c.society_ranks);
        let master = society_ranks.iter().position(|&r| r >= MASTER);
        let member = society_ranks.iter().position(|&r| r > 0);
        needs.push(Need {
            met: master.is_some(),
            what: "Master in a society".to_owned(),
            stands: match (master, member) {
                (Some(i), _) => SOCIETIES[i].to_owned(),
                (None, Some(i)) => format!("{}, not yet Master", SOCIETIES[i]),
                (None, None) => "Not in a society".to_owned(),
            },
        });
    }
    let free = state
        .main_pack
        .as_ref()
        .and_then(|m| m.decoration.as_ref())
        .filter(|d| d.items_capacity > 0)
        .map(|d| d.items_capacity - d.contained_items);
    let (slots, what) = match rules.slots {
        FreeSlots::Count(n) => (n, format!("{n} free pack slots")),
        FreeSlots::WornAndOne => {
            let n = u32::try_from(state.equipped.len()).unwrap_or(0) + 1;
            (
                n,
                match n {
                    1 => "1 free pack slot".to_owned(),
                    n => format!("{n} free pack slots for what you wear"),
                },
            )
        }
    };
    needs.push(Need {
        met: free.is_some_and(|f| i64::from(f) >= i64::from(slots)),
        what,
        stands: free.map_or_else(
            || "Not known yet".to_owned(),
            |f| format!("{} free", f.max(0)),
        ),
    });
    if let Some(most) = rules.most {
        needs.push(Need {
            met: done < most,
            what: format!("Enlightened fewer than {} times", count(most)),
            stands: if done == 0 {
                "None so far".to_owned()
            } else {
                format!("{done} so far")
            },
        });
    }
    needs
}

/// A number of enlightenments in words, the retail limit's; in figures for any other.
fn count(n: u32) -> String {
    match n {
        5 => "five".to_owned(),
        n => n.to_string(),
    }
}

/// What enlightenment number `n` is called: first to fifth, then 6th and on.
fn ordinal(n: u32) -> String {
    match n {
        1 => "first".to_owned(),
        2 => "second".to_owned(),
        3 => "third".to_owned(),
        4 => "fourth".to_owned(),
        5 => "fifth".to_owned(),
        n => {
            let end = match (n % 100, n % 10) {
                (11..=13, _) => "th",
                (_, 1) => "st",
                (_, 2) => "nd",
                (_, 3) => "rd",
                _ => "th",
            };
            format!("{n}{end}")
        }
    }
}

/// The title the enlightenment after `done` earns; after a limit of five, the last one's.
fn title(done: u32, rules: &Enlightenment) -> Option<&'static str> {
    let i = usize::try_from(done).ok()?;
    let last = TITLES.last().filter(|_| at_most(done, rules));
    TITLES.get(i).or(last).copied()
}

/// How the character stands, for the Profile tab.
fn standing(state: &GameState, rules: &Enlightenment) -> String {
    let done = times(state, rules);
    let needs = needs(state, rules);
    let (met, all) = (needs.iter().filter(|n| n.met).count(), needs.len());
    if at_most(done, rules) {
        return format!("Enlightened {} times, the most there is.", count(done));
    }
    if met == all {
        return if (rules.asks_also)(done + 1).is_some() {
            format!("All {all} needs met. The server asks for more.")
        } else {
            "Ready to enlighten at the Font.".to_owned()
        };
    }
    match done {
        0 => format!("Not yet enlightened. {met} of {all} needs met."),
        1 => format!("Enlightened once. {met} of {all} needs met."),
        d => format!("Enlightened {d} times. {met} of {all} needs met."),
    }
}

/// The planner's heading and the line under it.
fn heading(done: u32, rules: &Enlightenment) -> (String, String) {
    if at_most(done, rules) {
        return (
            format!("You have enlightened {} times", count(done)),
            "There is no further enlightenment.".to_owned(),
        );
    }
    let often = rules.most.map_or_else(
        || "You can enlighten any number of times.".to_owned(),
        |m| format!("A character can enlighten {} times.", count(m)),
    );
    (
        format!("Your {} enlightenment", ordinal(done + 1)),
        match title(done, rules) {
            Some(title) => format!("It earns the title {title}. {often}"),
            None => often,
        },
    )
}

impl Windows {
    /// Whether the planner is offered: the world has luminance and enlightenment and allows it.
    pub(super) fn enlightenment_shown(&self, state: &GameState) -> bool {
        state.allows_feature(FEATURE)
            && self.world.features.is_none_or(|f| f.luminance)
            && rules(state).is_some()
    }

    /// The Profile tab's enlightenment lines and the button that opens the planner, from `y`;
    /// where the next section starts.
    pub(super) fn enlightenment_section(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        y: f32,
    ) -> f32 {
        let Some(rules) = rules(state).filter(|_| self.enlightenment_shown(state)) else {
            return y;
        };
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.text(&section, area.x + 14.0 * k, y, "ENLIGHTENMENT");
        let y = y + 26.0 * k;
        let line = standing(state, rules);
        let caption = "Plan";
        let bw = kit::button_label_width(p, caption) + 24.0 * k;
        let button = Rect::new(area.right() - 20.0 * k - bw, y - 3.0 * k, bw, 24.0 * k);
        p.text_in(
            &label,
            Rect::new(
                area.x + 20.0 * k,
                button.y,
                button.x - area.x - 28.0 * k,
                button.h,
            ),
            Align::Left,
            &line,
        );
        if kit::button(p, ctx, button, caption, true) {
            self.open(WindowId::Enlightenment, ctx.time);
        }
        y + 32.0 * k
    }

    /// The planner's window: the needs, what changes, and the way back to the level asked for.
    pub(super) fn enlightenment_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let Some(rules) = rules(state).filter(|_| self.enlightenment_shown(state)) else {
            self.close(WindowId::Enlightenment);
            return;
        };
        let k = p.scale;
        let big =
            TextStyle::new(Family::Heading, 24.0, ctx.colours.heading()).edge(ctx.colours.edge());
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.5, ctx.colours.text()).edge(ctx.colours.edge());
        let value = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let green = 0xFF9F_E08A;
        let red = 0xFFF0_786A;
        let gold = 0xFFFF_CF6A;
        let x = body.x + 16.0 * k;
        let w = body.w - 32.0 * k;
        let mut y = body.y + 10.0 * k;
        let done = times(state, rules);
        let (heading, sub) = heading(done, rules);
        p.text(&big, x, y, &heading);
        y += 32.0 * k;
        p.text(&label, x, y, &sub);
        y += 28.0 * k;
        p.text(&section, x, y, "READY WHEN");
        y += 26.0 * k;
        for need in needs(state, rules) {
            let row = Rect::new(x, y, w, 20.0 * k);
            // A green mark for a need met, a red one for one not.
            let dot = 8.0 * k;
            p.fill(
                Rect::new(x + 4.0 * k, y + (row.h - dot) / 2.0, dot, dot),
                if need.met { green } else { red },
            );
            p.text_in(
                &value,
                Rect::new(x + 24.0 * k, y, w * 0.6, row.h),
                Align::Left,
                &need.what,
            );
            p.text_in(&label, row, Align::Right, &need.stands);
            y += 22.0 * k;
        }
        if let Some(also) = (rules.asks_also)(done + 1).filter(|_| !at_most(done, rules)) {
            y += 4.0 * k;
            for line in p.wrap(&label, &also, w) {
                p.text(&label, x, y, &line);
                y += 16.0 * k;
            }
        }
        y += 12.0 * k;
        p.text(&section, x, y, "WHAT CHANGES");
        y += 26.0 * k;
        let title = title(done, rules).map_or_else(String::new, |t| format!("The title {t}."));
        let gain = rules.gain.replace("{title}", &title);
        let columns: [(&str, u32, &str); 3] = [
            ("You gain", green, gain.as_str()),
            ("You lose", red, rules.lose),
            ("You keep", gold, rules.keep),
        ];
        let col_w = (w - 2.0 * 14.0 * k) / 3.0;
        let mut bottom = y;
        for (i, (head, colour, text)) in columns.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let cx = x + i as f32 * (col_w + 14.0 * k);
            let head_style = TextStyle::new(Family::Body, 12.5, *colour).edge(ctx.colours.edge());
            p.text(&head_style, cx, y, head);
            let mut ty = y + 18.0 * k;
            for sentence in text.split_inclusive(". ") {
                for line in p.wrap(&small, sentence.trim(), col_w) {
                    p.text(&small, cx, ty, &line);
                    ty += 16.0 * k;
                }
            }
            bottom = bottom.max(ty);
        }
        y = bottom + 10.0 * k;
        p.fill(Rect::new(x, y, w, 1.0 * k), 0x60C8_B27A);
        y += 9.0 * k;
        let level = rules.level_after(done);
        let back = experience_for(state, level).map_or_else(String::new, |xp| {
            format!(
                "Getting back to level {level} takes {} XP. ",
                crate::ui::hud::grouped(xp)
            )
        });
        let foot = format!("{back}{}", rules.place);
        for line in p.wrap(&label, &foot, w) {
            p.text(&label, x, y, &line);
            y += 16.0 * k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::CharacterInfo;

    fn ready() -> GameState {
        let mut info = CharacterInfo {
            enlightenment: Some(1),
            society_ranks: [0, MASTER, 0],
            ..CharacterInfo::default()
        };
        // Ten ranks of each aura a Seer raises, five of the rest: 65.
        for id in &AURAS[..4] {
            info.aug_ints.insert(*id, 10);
        }
        for id in &AURAS[4..9] {
            info.aug_ints.insert(*id, 5);
        }
        GameState {
            level: 275,
            total_xp: LEVEL_XP,
            character_info: Some(info),
            main_pack: Some(crate::ui::game::Item {
                decoration: Some(pyreal_client_contract::view::SlotDecoration {
                    items_capacity: 102,
                    contained_items: 70,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..GameState::default()
        }
    }

    #[test]
    fn the_planner_is_not_offered_on_dreamweave() {
        let w = Windows::default();
        let mut state = ready();
        assert!(w.enlightenment_shown(&state));
        state.server_id = Some("levistras".into());
        assert!(w.enlightenment_shown(&state));
        state.server_id = Some(super::super::dreamweave::ID.into());
        assert!(!w.enlightenment_shown(&state));
    }

    fn retail(s: &GameState) -> Vec<Need> {
        needs(s, rules(s).expect("enlightenment"))
    }

    /// `ready` on the server `id`, its property reading `times`, at `level`.
    fn on(id: &str, times: i32, level: u32) -> (GameState, &'static Enlightenment) {
        let mut s = ready();
        s.server_id = Some(id.to_owned());
        s.level = level;
        if let Some(c) = s.character_info.as_mut() {
            c.enlightenment = Some(times);
        }
        let mut totals = vec![0; 273];
        totals.extend([184_493_669_177, 187_835_858_847, LEVEL_XP]);
        s.level_totals = totals.into();
        let r = rules(&s).expect("enlightenment");
        (s, r)
    }

    #[test]
    fn infinite_leaftide_asks_a_higher_level_each_time_and_has_no_limit() {
        // The sixth: level 280, with no auras or society asked for yet.
        let (s, r) = on("infinite-leaftide", 5, 279);
        let n = needs(&s, r);
        assert_eq!(n.len(), 2, "{n:?}");
        assert_eq!(n[0].what, "Level 280");
        assert_eq!(n[0].stands, "Level 279. 17,690,070,198 XP to go.");
        assert_eq!(n[1].what, "1 free pack slot");
        let (big, sub) = heading(5, r);
        assert_eq!(big, "Your 6th enlightenment");
        assert_eq!(sub, "You can enlighten any number of times.");
        assert!(!at_most(5_000, r));
        // The auras join from the 11th, the society from the 31st.
        assert_eq!(needs(&on("infinite-leaftide", 10, 285).0, r).len(), 3);
        assert_eq!(needs(&on("infinite-leaftide", 30, 305).0, r).len(), 4);
        let (s, r) = on("infinite-leaftide", 5, 280);
        assert_eq!(
            standing(&s, r),
            "All 2 needs met. The server asks for more."
        );
    }

    #[test]
    fn conquest_asks_level_300_to_the_hundredth() {
        let (s, r) = on("conquest", 23, 300);
        let n = needs(&s, r);
        assert_eq!((n[0].what.as_str(), n[0].met), ("Level 300", true));
        assert_eq!(n[0].stands, "Level 300");
        assert_eq!(n[3].what, "Enlightened fewer than 100 times");
        assert_eq!(heading(22, r).0, "Your 23rd enlightenment");
        assert_eq!(heading(100, r).0, "You have enlightened 100 times");
        let (s, r) = on("conquest", 0, 275);
        assert_eq!(
            needs(&s, r)[0].stands,
            "Level 275. 102,388,339,928 XP to go."
        );
        assert_eq!(standing(&s, r), "Not yet enlightened. 2 of 3 needs met.");
    }

    #[test]
    fn jawntide_counts_its_own_steps_and_asks_for_no_auras_or_society() {
        let (s, r) = on("jawntide", 7, 275);
        let n = needs(&s, r);
        assert_eq!(n.len(), 3);
        assert_eq!(n[2].stands, "3 so far");
        assert_eq!(standing(&s, r), "Ready to enlighten at the Font.");
        assert!(at_most(times(&on("jawntide", 10, 275).0, r), r));
    }

    #[test]
    fn a_character_meeting_the_server_s_checks_meets_every_need() {
        let n = retail(&ready());
        assert!(n.iter().all(|n| n.met), "{n:?}");
        assert_eq!(n[2].stands, "Eldrytch Web");
        assert_eq!(n[3].stands, "32 free");
        assert_eq!(n[4].stands, "1 so far");
    }

    #[test]
    fn each_need_says_how_far_off_the_character_is() {
        let mut s = ready();
        s.level = 268;
        s.total_xp = LEVEL_XP - 41_206_118_402;
        if let Some(c) = s.character_info.as_mut() {
            c.aug_ints.insert(333, 8);
            c.society_ranks = [101, 0, 0];
            c.enlightenment = Some(5);
        }
        let n = retail(&s);
        assert_eq!(n[0].stands, "Level 268. 41,206,118,402 XP to go.");
        assert!(!n[0].met);
        assert_eq!(n[1].stands, "63 of 65 ranks");
        assert_eq!(n[2].stands, "Celestial Hand, not yet Master");
        assert!(!n[4].met);
    }
}
