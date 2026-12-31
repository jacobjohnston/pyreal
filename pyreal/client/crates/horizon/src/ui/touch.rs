//! The touch screen's controls: the thumbstick under the thumb, the buttons at the right, and
//! RynthSuite's strip at the top left, small until its switches are asked for. They are drawn
//! under every window and the HUD, and only once the screen has been touched.

use pyreal_client_contract::actions::{mapped as m, movement};
use pyreal_primitives::num::math;
use pyreal_rynthai_panel::interface::{Key, Request};

use super::game::GameState;
use super::paint::{Align, Painter, TextStyle};
use super::panels::Windows;
use super::Outcome;
use crate::art::Family;
use crate::draw::{with_alpha, Argb, Rect};

/// What a button on the screen does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Attack,
    Jump,
    /// A short jump ahead, at a walk: held to charge it where the player stands.
    Hop,
    Use,
    Target,
    /// The next monster out from the one selected.
    NextTarget,
    /// Open the nearest corpse not opened yet.
    Corpse,
    Combat,
    /// RynthSuite's dashboard, open or closed.
    Rynth,
    /// Its macro, started or stopped.
    Run,
    /// Hunting: its switch, and the macro with it when it goes on.
    Hunt,
    Switch(Key),
    Pets,
    /// The player's wheels.
    Wheel,
    /// The strip at the left, shown or put away.
    Bar,
    /// The player turned right round.
    TurnRound,
    /// Running on with no thumb on the stick, or no longer.
    AutoRun,
}

impl Act {
    /// The game's action held down for as long as the button is, for one that is held.
    #[must_use]
    pub const fn held(self) -> Option<u32> {
        match self {
            Self::Jump => Some(movement::JUMP.0),
            _ => None,
        }
    }
}

/// The controls as last drawn, and what the fingers have done with them since.
#[derive(Debug, Default)]
pub struct Touch {
    /// The screen has been touched.
    pub on: bool,
    /// Where each button is, for the fingers.
    pub rects: Vec<(Act, Rect)>,
    /// The buttons under a finger now, and those pressed since they were last drawn.
    pub down: Vec<Act>,
    pub taps: Vec<Act>,
    /// The thumbstick's middle and where the thumb is.
    pub thumb: Option<((f32, f32), (f32, f32))>,
    /// The player is asked to turn right round.
    pub turn_round: bool,
    /// The player runs on by themselves, and the lock that asks it while a thumb is held ahead.
    pub auto: bool,
    pub lock: Option<((f32, f32), bool)>,
    /// The player is in a combat stance.
    pub fights: bool,
    /// The player runs unless the walk key is held, by their own setting.
    pub runs: bool,
    screen: (f32, f32),
    /// How far out the half moon is, 0 put away and 1 out, and when that was so.
    moon: f32,
    moon_at: f64,
    /// The wheels, and the finger on the one open.
    pub wheels: super::wheel::Wheels,
    pub finger: Option<super::wheel::Finger>,
}

pub(super) const GROUND: Argb = 0xFF10_1820;
/// What dims the screen under a wheel.
pub(super) const EDGE_LIGHT: Argb = 0xFF00_0000;
pub(super) const RIM: Argb = 0xFFB8_C8D8;
const WORDS: Argb = 0xFFFF_FFFF;
const EDGE: Argb = 0xFF00_0000;
pub(super) const ON: Argb = 0xFF2E_A35A;

fn round(p: &mut Painter<'_>, r: Rect, glass: Glass, pressed: bool, points: f32, name: &str) {
    let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    // Pressed, it gives a little; let go, the world shows through it.
    let (size, alpha) = if pressed { (0.95, 1.0) } else { (1.0, 0.72) };
    let glass = if pressed && glass == Glass::Plain {
        Glass::Hot
    } else {
        glass
    };
    orb(p, at, r.w / 2.0 * size, glass, alpha);
    words(p, r, points, name);
}

pub(super) fn words(p: &mut Painter<'_>, r: Rect, points: f32, name: &str) {
    let style = TextStyle::new(Family::Body, points / p.scale, WORDS).edge(EDGE);
    p.text_in(&style, r, Align::Centre, name);
}

/// Which of the wrapped `lines` has the caret, the `|` after those typed in `before`.
fn caret_line<S: AsRef<str>>(lines: &[S], before: &str) -> usize {
    let mut typed = before.matches('|').count();
    for (i, l) in lines.iter().enumerate() {
        let here = l.as_ref().matches('|').count();
        if here > typed {
            return i;
        }
        typed -= here;
    }
    0
}

/// What is being typed, across the top of the screen over everything: the keyboard on the screen
/// covers the foot, where the chat's line is. Its last lines, with the caret in them.
pub fn typing(p: &mut Painter<'_>, before: &str, after: &str) {
    const LINES: usize = 3;
    let u = p.screen.1 / 1600.0;
    let style = TextStyle::new(Family::Body, 46.0 * u / p.scale, WORDS).edge(EDGE);
    let (w, pad) = (p.screen.0 * 0.62, 26.0 * u);
    let text = format!("{before}|{after}");
    let lines = p.wrap(&style, &text, w - 2.0 * pad);
    let at = caret_line(&lines, before);
    let first = (at + 1)
        .saturating_sub(LINES)
        .min(lines.len().saturating_sub(1));
    let shown = &lines[first..(first + LINES).min(lines.len())];
    let h = p.line_height(&style).max(56.0 * u);
    #[allow(clippy::cast_precision_loss)] // a few lines
    let r = Rect::new(
        (p.screen.0 - w) / 2.0,
        90.0 * u,
        w,
        h * shown.len().max(1) as f32 + 2.0 * pad,
    );
    p.fill_as_is(r, with_alpha(RIM, 0.9));
    p.fill_as_is(r.inset(3.0), GROUND);
    let mut y = r.y + pad;
    for line in shown {
        p.text(&style, r.x + pad, y, line);
        y += h;
    }
}

use pyreal_rynthai_panel::glyphs::Glyph;

use super::orb::{orb, orb_scaled, spring, Glass};
use super::wheel::{face, picture, Picture, Ring};

/// The half moon at the left edge, in pixels of a screen 1600 high: how long it takes to pop out,
/// its tab's middle, its reach, a button on it across, and where its buttons stand, how far from
/// the tab and at what turn from straight across: three near it, the rest spread between the last
/// turn and its other side.
const POP: f32 = 0.28;
const HUB: (f32, f32) = (24.0, 500.0);
const MOON: f32 = 532.0;
const MOON_BUTTON: f32 = 172.0;
const INNER: [(f32, f32); 3] = [(218.0, -0.98), (218.0, 0.0), (218.0, 0.98)];
const OUTER: (f32, f32) = (405.0, 1.3);
/// The game's picture of an elemental essence.
const PET_ICON: u32 = 100_670_274;

/// A button on the half moon.
struct MoonButton {
    act: Act,
    name: &'static str,
    shows: Picture,
    glass: Glass,
    usable: bool,
    at: (f32, f32),
}

impl Touch {
    /// The thumbstick's middle and its reach while no thumb is on it, on a screen `h` high: clear
    /// of the half moon while that is out.
    #[must_use]
    pub fn knob(&self, h: f32) -> ((f32, f32), f32) {
        let u = h / 1600.0;
        let x = if self.wheels.bar_away { 380.0 } else { 680.0 };
        ((x * u, 800.0 * u), 100.0 * u)
    }

    /// Draw the controls, and do what was pressed.
    pub fn frame(
        &mut self,
        p: &mut Painter<'_>,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        out: &mut Outcome,
    ) {
        self.rects.clear();
        if !self.on {
            return;
        }
        // Sized by the screen, not the interface's scale: a finger is no smaller for it.
        let u = p.screen.1 / 1600.0;
        self.screen = p.screen;
        let peace = !matches!(state.combat_mode, 2 | 4 | 8);
        self.fights = !peace;
        self.auto &= state.health.max == 0 || state.health.current > 0;
        self.runs = state.option(pyreal_client_contract::view::PlayerOption::ToggleRun);
        self.taps.append(&mut self.wheels.acts);
        for act in std::mem::take(&mut self.taps) {
            self.press(act, state, windows, now, out);
        }
        if let Some((middle, at)) = self.thumb {
            let reach = crate::runtime::THUMB_REACH * p.screen.1;
            orb(p, middle, reach, Glass::Faint, 1.0);
            let (dx, dy) = (at.0 - middle.0, at.1 - middle.1);
            let k = (reach / math::hypotf(dx, dy).max(1.0)).min(1.0);
            orb(
                p,
                (middle.0 + dx * k, middle.1 + dy * k),
                reach * 0.45,
                Glass::Plain,
                0.9,
            );
        } else {
            // Where a thumb would go, and what two taps turn the player round on.
            let (at, r) = self.knob(p.screen.1);
            if self.auto {
                orb(p, at, r, Glass::On, 0.9);
                face(p, at, r * 2.0, &Picture::Glyph(Glyph::ArrowUp), "Running");
            } else {
                orb(p, at, r, Glass::Faint, 0.5);
            }
        }
        if let Some((at, on)) = self.lock {
            let r = 70.0 * u;
            orb(p, at, r, if on { Glass::Hot } else { Glass::Plain }, 0.9);
            let side = r * 1.1;
            let mark = Rect::new(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
            picture(p, &Picture::Glyph(Glyph::Lock), mark);
        }
        // The buttons, about the right thumb: each its middle from the right and from the top.
        let right = p.screen.0;
        let fight = if state.combat_mode == 8 {
            "Cast"
        } else {
            "Attack"
        };
        for (act, name, across, y, size, glass) in [
            (Act::Attack, fight, 190.0, 1230.0, 220.0, Glass::Red),
            (Act::Jump, "Jump", 400.0, 1300.0, 150.0, Glass::Plain),
            (Act::Hop, "Hop", 565.0, 1215.0, 130.0, Glass::Plain),
            (Act::Use, "Use", 390.0, 1105.0, 150.0, Glass::Plain),
            (Act::Target, "Target", 250.0, 985.0, 150.0, Glass::Plain),
            (Act::Corpse, "Loot", 420.0, 930.0, 150.0, Glass::Plain),
            (
                Act::Combat,
                if peace { "Fight" } else { "Peace" },
                90.0,
                1010.0,
                130.0,
                Glass::Plain,
            ),
        ] {
            let d = size * u;
            let r = Rect::new(right - across * u - d / 2.0, y * u - d / 2.0, d, d);
            round(p, r, glass, self.down.contains(&act), 34.0 * u, name);
            self.rects.push((act, r));
        }
        self.moon(p, state, windows, now, u);
    }

    /// The half moon at the left edge: RynthSuite's dashboard, its macro, hunting and switches, and
    /// the wheel. Put away it is a tab on the edge, and the macro's Stop while it runs, which is
    /// where Run is: never out of reach, and never moved.
    fn moon(
        &mut self,
        p: &mut Painter<'_>,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        u: f32,
    ) {
        let away = self.wheels.bar_away;
        #[allow(clippy::cast_possible_truncation)] // a frame
        let dt = (now - self.moon_at).clamp(0.0, 0.1) as f32;
        self.moon_at = now;
        let step = dt / POP;
        self.moon = (self.moon + if away { -step * 1.4 } else { step }).clamp(0.0, 1.0);
        let out = if away {
            self.moon * self.moon
        } else {
            spring(self.moon)
        };
        let hub = (HUB.0 * u, HUB.1 * u);
        let d = MOON_BUTTON * u;
        let was = p.fade;
        if self.moon > 0.0 {
            p.fade = was * (self.moon * 2.0).min(1.0);
            orb_scaled(p, (0.0, hub.1), MOON * u, Glass::Moon, 1.0, out.max(0.05));
        }
        for b in self.moon_buttons(state, windows, now) {
            // Stop is there whether the moon is or not.
            let stays = b.act == Act::Run && b.glass == Glass::Red;
            if self.moon <= 0.0 && !stays {
                continue;
            }
            let (far, turn) = b.at;
            let far = far * u * if stays { 1.0 } else { out };
            let at = (
                hub.0 + far * math::cosf(turn),
                hub.1 + far * math::sinf(turn),
            );
            p.fade = if stays {
                was
            } else {
                was * (self.moon * 1.6 - 0.4).clamp(0.0, 1.0)
            };
            let pressed = self.down.contains(&b.act);
            let glass = if pressed { Glass::Hot } else { b.glass };
            orb(
                p,
                at,
                d / 2.0 * if pressed { 0.95 } else { 1.0 },
                glass,
                1.0,
            );
            if !b.usable {
                p.fade *= 0.4;
            }
            face(p, at, d, &b.shows, b.name);
            // Pressed only where it stands, not on its way.
            if stays || (!away && self.moon > 0.6) {
                self.rects
                    .push((b.act, Rect::new(at.0 - d / 2.0, at.1 - d / 2.0, d, d)));
            }
        }
        p.fade = was;
        let pressed = self.down.contains(&Act::Bar);
        let r = 105.0 * u;
        orb(
            p,
            hub,
            r,
            if pressed { Glass::Hot } else { Glass::Plain },
            1.0,
        );
        let caret = Picture::Glyph(if away {
            Glyph::CaretRight
        } else {
            Glyph::CaretLeft
        });
        let side = 84.0 * u;
        picture(
            p,
            &caret,
            Rect::new(hub.0 + 2.0 * u, hub.1 - side / 2.0, side, side),
        );
        self.rects
            .push((Act::Bar, Rect::new(0.0, hub.1 - r, hub.0 + r, 2.0 * r)));
    }

    /// What is on the half moon, and how far from the tab and at what turn each stands.
    fn moon_buttons(&self, state: &GameState, windows: &mut Windows, now: f64) -> Vec<MoonButton> {
        let glyph = Picture::Glyph;
        let mut all = vec![MoonButton {
            act: Act::Wheel,
            name: "Wheel",
            shows: glyph(Glyph::SquaresFour),
            glass: Glass::Plain,
            usable: true,
            at: OUTER,
        }];
        if !windows.rynthsuite {
            return all;
        }
        let view = windows.rynthai_view(state, now);
        let runs = view.run.runs();
        let hunts = view.hunt.on;
        let mut put = |act, name, shows, glass, usable, at| {
            all.push(MoonButton {
                act,
                name,
                shows,
                glass,
                usable,
                at,
            });
        };
        put(
            Act::Rynth,
            "Rynth",
            glyph(Glyph::Sliders),
            Glass::Plain,
            true,
            INNER[0],
        );
        put(
            Act::Run,
            if runs { "Stop" } else { "Run" },
            glyph(if runs { Glyph::Stop } else { Glyph::Play }),
            if runs { Glass::Red } else { Glass::Plain },
            view.run_not.is_none(),
            INNER[1],
        );
        put(
            Act::Hunt,
            if state.in_dungeon { "Patrol" } else { "Hunt" },
            glyph(Glyph::Crosshair),
            if hunts { Glass::On } else { Glass::Plain },
            hunts || view.hunt.not.is_none(),
            INNER[2],
        );
        for (key, name, g, s) in [
            (Key::Combat, "Combat", Glyph::Knife, &view.combat),
            (Key::Buffing, "Buffs", Glyph::Sparkle, &view.buffing),
            (Key::Looting, "Loot", Glyph::TreasureChest, &view.looting),
            (Key::Navigation, "Nav", Glyph::Footprints, &view.navigation),
        ] {
            let glass = if s.on { Glass::On } else { Glass::Plain };
            let usable = s.on || s.not.is_none();
            put(Act::Switch(key), name, glyph(g), glass, usable, OUTER);
        }
        if let Some(on) = view.remote.pet_summon {
            let glass = if on { Glass::On } else { Glass::Plain };
            put(
                Act::Pets,
                "Pets",
                Picture::Icon(PET_ICON),
                glass,
                true,
                OUTER,
            );
        }
        let outer: Vec<&mut MoonButton> = all.iter_mut().filter(|b| b.at == OUTER).collect();
        #[allow(clippy::cast_precision_loss)] // a few buttons
        let gap = 2.0 * OUTER.1 / outer.len().saturating_sub(1).max(1) as f32;
        #[allow(clippy::cast_precision_loss)] // a few buttons
        for (i, b) in outer.into_iter().enumerate() {
            b.at.1 = i as f32 * gap - OUTER.1;
        }
        all
    }

    fn press(
        &mut self,
        act: Act,
        state: &GameState,
        windows: &mut Windows,
        now: f64,
        out: &mut Outcome,
    ) {
        let mut ask = None;
        let mut not = None;
        match act {
            Act::Attack => out.action_taps.push(match state.combat_mode {
                2 | 4 => m::COMBAT_MEDIUM_ATTACK.0,
                8 => m::COMBAT_CAST_CURRENT_SPELL.0,
                // At peace it readies the weapon.
                _ => super::ACTION_TOGGLE_COMBAT,
            }),
            Act::Combat => out.action_taps.push(super::ACTION_TOGGLE_COMBAT),
            Act::Use => out.action_taps.push(m::USE.0),
            Act::Target => out.action_taps.push(m::SELECTION_CLOSEST_MONSTER.0),
            Act::NextTarget => out.action_taps.push(m::SELECTION_NEXT_MONSTER.0),
            Act::Corpse => out
                .action_taps
                .push(m::SELECTION_USE_CLOSEST_UNOPENED_CORPSE.0),
            Act::Jump | Act::Hop => {}
            Act::TurnRound => self.turn_round = true,
            Act::AutoRun => self.auto = !self.auto,
            Act::Wheel => self.wheels.toggle(Ring::Main, self.screen),
            Act::Bar => self.wheels.toggle_bar(),
            Act::Rynth => windows.toggle(super::panels::WindowId::RynthAi, now),
            Act::Run => {
                // The macro walks for itself.
                self.auto = false;
                let view = windows.rynthai_view(state, now);
                let runs = view.run.runs();
                match view.run_not {
                    Some(why) if !runs => not = Some(why),
                    _ => ask = Some(Request::Run(!runs)),
                }
            }
            Act::Hunt => {
                self.auto = false;
                let view = windows.rynthai_view(state, now);
                let on = view.hunt.on;
                match view.hunt.not {
                    Some(why) if !on => not = Some(why),
                    _ => {
                        ask = Some(Request::Switch(Key::Hunt, !on));
                        // Hunting is nothing without the macro running.
                        if !on && !view.run.runs() && view.run_not.is_none() {
                            windows.rynthai_request(state, now, Request::Run(true), out);
                        }
                    }
                }
            }
            Act::Switch(key) => {
                let view = windows.rynthai_view(state, now);
                let s = match key {
                    Key::Combat => view.combat,
                    Key::Buffing => view.buffing,
                    Key::Looting => view.looting,
                    Key::Navigation => view.navigation,
                    _ => view.hunt,
                };
                match s.not {
                    Some(why) if !s.on => not = Some(why),
                    _ => ask = Some(Request::Switch(key, !s.on)),
                }
            }
            Act::Pets => {
                let on = windows.rynthai_view(state, now).remote.pet_summon == Some(true);
                ask = Some(Request::SummonPets(!on));
            }
        }
        if let Some(r) = ask {
            windows.rynthai_request(state, now, r, out);
        }
        if let Some(why) = not {
            out.requests
                .push(pyreal_client_contract::UiRequest::DisplayChatText {
                    feedback: pyreal_client_contract::feedback::Feedback::LOCAL,
                    channel: pyreal_client_model::chat::text_type::DEFAULT,
                    text: format!("RynthAi: {why}"),
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::caret_line;

    #[test]
    fn the_caret_is_found_past_a_bar_that_was_typed() {
        assert_eq!(caret_line(&["a | b", "c", "d|e"], "a | b c d"), 2);
        assert_eq!(caret_line(&["a", "b|c | d"], "a b"), 1);
        assert_eq!(caret_line(&["a || b"], "a |"), 0);
    }
}
