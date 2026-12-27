//! The enlightenment planner: what the character still needs before the Font of Enlightenment
//! and Rebirth takes them, and what enlightening gives, takes and leaves. It plans and never
//! acts. Enlightenment came with the Spring 2014 patch, so only a world with luminance has it, and
//! a world may turn the planner off (`enlightenment_calculator`). DreamWeave retired
//! enlightenment in August 2026, so the planner is not offered there.
//!
//! The needs are the server's own checks: level 275, the luminance auras but the two skill credit
//! ones at full rank (65 ranks), Master of a society, 25 free slots in the main pack, and fewer
//! than five enlightenments.

use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::Rect;
use crate::ui::game::GameState;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The world policy's key for the planner.
pub const FEATURE: &str = "enlightenment_calculator";

/// The level enlightenment asks for, and the experience it takes to reach it.
pub const LEVEL: u32 = 275;
pub const LEVEL_XP: u64 = 191_226_310_247;

/// The most times a character can enlighten.
pub const MAX_TIMES: i32 = 5;

/// The luminance auras the server counts, and the ranks they make at full: every aura but the two
/// that give skill credits.
pub const AURAS: [u32; 11] = [333, 334, 335, 336, 338, 339, 340, 342, 343, 344, 365];
pub const AURA_RANKS: i32 = 65;

/// The free main pack slots asked for.
pub const FREE_SLOTS: i32 = 25;

/// A society rank of Master.
pub const MASTER: i32 = 1001;

/// The societies, in the order of [`pyreal_client_contract::view::CharacterInfo::society_ranks`].
pub const SOCIETIES: [&str; 3] = ["Celestial Hand", "Eldrytch Web", "Radiant Blood"];

/// The title each enlightenment earns, the first first.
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
    pub what: &'static str,
    pub stands: String,
}

/// How many times the character has enlightened.
#[must_use]
pub fn times(state: &GameState) -> i32 {
    state
        .character_info
        .as_ref()
        .and_then(|c| c.enlightenment)
        .unwrap_or(0)
        .max(0)
}

/// The five needs, as the character stands.
#[must_use]
pub fn needs(state: &GameState) -> Vec<Need> {
    let info = state.character_info.as_ref();
    let level = state.level;
    let level_need = Need {
        met: level >= LEVEL,
        what: "Level 275",
        stands: if level >= LEVEL {
            format!("Level {level}")
        } else {
            format!(
                "Level {level}. {} XP to go.",
                crate::ui::hud::grouped(LEVEL_XP.saturating_sub(state.total_xp))
            )
        },
    };
    let ranks: i32 = info.map_or(0, |c| {
        AURAS
            .iter()
            .map(|id| c.aug_ints.get(id).copied().unwrap_or(0).max(0))
            .sum()
    });
    let auras = Need {
        met: ranks >= AURA_RANKS,
        what: "Every luminance aura but the skill credit ones",
        stands: if ranks >= AURA_RANKS {
            "Done".to_owned()
        } else {
            format!("{ranks} of {AURA_RANKS} ranks")
        },
    };
    let society_ranks = info.map_or([0; 3], |c| c.society_ranks);
    let master = society_ranks.iter().position(|&r| r >= MASTER);
    let member = society_ranks.iter().position(|&r| r > 0);
    let society = Need {
        met: master.is_some(),
        what: "Master in a society",
        stands: match (master, member) {
            (Some(i), _) => SOCIETIES[i].to_owned(),
            (None, Some(i)) => format!("{}, not yet Master", SOCIETIES[i]),
            (None, None) => "Not in a society".to_owned(),
        },
    };
    let free = state
        .main_pack
        .as_ref()
        .and_then(|m| m.decoration.as_ref())
        .filter(|d| d.items_capacity > 0)
        .map(|d| d.items_capacity - d.contained_items);
    let slots = Need {
        met: free.is_some_and(|f| f >= FREE_SLOTS),
        what: "25 free pack slots",
        stands: free.map_or_else(
            || "Not known yet".to_owned(),
            |f| format!("{} free", f.max(0)),
        ),
    };
    let done = times(state);
    let count = Need {
        met: done < MAX_TIMES,
        what: "Enlightened fewer than five times",
        stands: if done == 0 {
            "None so far".to_owned()
        } else {
            format!("{done} so far")
        },
    };
    vec![level_need, auras, society, slots, count]
}

/// What the next enlightenment is called, first to fifth.
fn ordinal(n: i32) -> &'static str {
    match n {
        0 => "first",
        1 => "second",
        2 => "third",
        3 => "fourth",
        _ => "fifth",
    }
}

impl Windows {
    /// Whether the planner is offered: the world has luminance and allows it, and is not
    /// DreamWeave, which has no enlightenment.
    pub(super) fn enlightenment_shown(&self, state: &GameState) -> bool {
        state.allows_feature(FEATURE)
            && self.world.features.is_none_or(|f| f.luminance)
            && !super::dreamweave::on_dreamweave(state)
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
        if !self.enlightenment_shown(state) {
            return y;
        }
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.text(&section, area.x + 14.0 * k, y, "ENLIGHTENMENT");
        let y = y + 26.0 * k;
        let done = times(state);
        let met = needs(state).iter().filter(|n| n.met).count();
        let line = match (done, met) {
            (d, _) if d >= MAX_TIMES => "Enlightened five times, the most there is.".to_owned(),
            (_, 5) => "Ready to enlighten at the Font.".to_owned(),
            (0, m) => format!("Not yet enlightened. {m} of 5 needs met."),
            (1, m) => format!("Enlightened once. {m} of 5 needs met."),
            (d, m) => format!("Enlightened {d} times. {m} of 5 needs met."),
        };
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

    /// The planner's window: the needs, what changes, and the way back to level 275.
    pub(super) fn enlightenment_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        if !self.enlightenment_shown(state) {
            self.close(WindowId::Enlightenment);
            return;
        }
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
        let done = times(state);
        let (heading, sub) = if done >= MAX_TIMES {
            (
                "You have enlightened five times".to_owned(),
                "There is no further enlightenment.".to_owned(),
            )
        } else {
            let i = usize::try_from(done).unwrap_or(0).min(TITLES.len() - 1);
            (
                format!("Your {} enlightenment", ordinal(done)),
                format!(
                    "It earns the title {}. A character can enlighten five times.",
                    TITLES[i]
                ),
            )
        };
        p.text(&big, x, y, &heading);
        y += 32.0 * k;
        p.text(&label, x, y, &sub);
        y += 28.0 * k;
        p.text(&section, x, y, "READY WHEN");
        y += 26.0 * k;
        for need in needs(state) {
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
                need.what,
            );
            p.text_in(&label, row, Align::Right, &need.stands);
            y += 22.0 * k;
        }
        y += 12.0 * k;
        p.text(&section, x, y, "WHAT CHANGES");
        y += 26.0 * k;
        let title = TITLES[usize::try_from(done).unwrap_or(0).min(TITLES.len() - 1)];
        let gain = format!(
            "1 point in every skill. 2 points of Vitality. The title {title}. An attribute reset certificate."
        );
        let columns: [(&str, u32, &str); 3] = [
            ("You gain", green, gain.as_str()),
            (
                "You lose",
                red,
                "All experience. You start again at level 1. Luminance and auras, but for the skill credit auras. Aetheria and luminance gain, until you earn them again.",
            ),
            (
                "You keep",
                gold,
                "Augmentations and skill credits. Quest flags and kill tasks. Buffs and your spellbook. Your society, after its test again.",
            ),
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
        let foot = format!(
            "Getting back to level 275 takes {} XP. You enlighten at the Font of Enlightenment and Rebirth in the Temple of the Font.",
            crate::ui::hud::grouped(LEVEL_XP)
        );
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

    #[test]
    fn a_character_meeting_the_server_s_checks_meets_every_need() {
        let n = needs(&ready());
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
        let n = needs(&s);
        assert_eq!(n[0].stands, "Level 268. 41,206,118,402 XP to go.");
        assert!(!n[0].met);
        assert_eq!(n[1].stands, "63 of 65 ranks");
        assert_eq!(n[2].stands, "Celestial Hand, not yet Master");
        assert!(!n[4].met);
    }
}
