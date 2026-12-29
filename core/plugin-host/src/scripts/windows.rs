//! The scripts' windows as the host lets them stand: each under a strip the host draws, with the
//! window's name, its script's and a close button; none over the player's questions; and none the
//! script did not list, over the screen without a strip, or back after the player closed it. The
//! player may put one in a window of its own, out of the game's.

use pyreal_plugin_api::{Event, Value};
use pyreal_plugin_immediate::{Button, Frame, Rect, Window};

use super::{Hud, ScriptSlot, HUD};
use crate::calls::Shared;
use crate::PluginHost;

/// The strip's height in logical pixels: the top of a window's rectangle, or just above one that
/// asks for none.
pub const STRIP: f32 = 22.0;
/// The least of a strip that stays on the screen, its close button with it.
const LEAST: f32 = 66.0;
/// A hud's lists, menus and tooltips are numbered from its own number times this.
const PER_HUD: i64 = 1000;

/// A script's hud: its plugin's id, and the hud's number.
pub type HudOf = (String, i64);

/// The hud a window belongs to, itself or one of its lists.
fn hud_of(window: u32) -> i64 {
    match i64::from(window) {
        id if id < PER_HUD => id,
        id => id / PER_HUD,
    }
}

/// A part of a strip the player presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Close,
    /// Into a window of its own, or back.
    Pop,
    /// The rest of the strip, which holds a window of its own.
    Bar,
}

/// A hud in a window of its own, out of the game's.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptPopout {
    pub hud: HudOf,
    /// The hud's name and its script's.
    pub title: String,
    /// What it shows of the plugins' area: the hud, its strip and its open lists.
    pub area: Rect,
    /// The hud's own upper left corner there.
    pub corner: (f32, f32),
    /// Where it stood last.
    pub at: Option<(i32, i32)>,
}

/// A strip to draw over a script's window.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptStrip {
    pub plugin: String,
    pub window: u32,
    pub rect: Rect,
    /// The close button's square, and whether the pointer is on it.
    pub close: Rect,
    pub over_close: bool,
    /// The same of its Pop Out button, where it has one: Dock on a window of its own.
    pub pop: Option<Rect>,
    pub over_pop: bool,
    pub out: bool,
    /// The window's name and its script's.
    pub name: String,
    pub script: String,
}

/// The close button of a strip.
fn close_of(strip: Rect) -> Rect {
    Rect {
        x: strip.x + strip.w - STRIP,
        w: STRIP,
        ..strip
    }
}

/// The Pop Out button of a strip.
fn pop_of(strip: Rect) -> Rect {
    let close = close_of(strip);
    Rect {
        x: close.x - STRIP,
        ..close
    }
}

/// The strip of a window at `r` that is a window of its own.
fn strip_out(r: Rect, frameless: bool) -> Rect {
    Rect {
        y: if frameless { r.y - STRIP } else { r.y },
        w: r.w.max(LEAST),
        h: STRIP,
        ..r
    }
}

fn both(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}

/// Where the strip of a window at `r` goes on a screen `sw` by `sh`: always within reach.
fn strip_of(r: Rect, (sw, sh): (f32, f32), frameless: bool) -> Rect {
    let x = r.x.clamp(0.0, (sw - LEAST).max(0.0));
    let right = (r.x + r.w).min(sw).max(x + LEAST);
    let y = if frameless { r.y - STRIP } else { r.y };
    Rect {
        x,
        y: y.clamp(0.0, (sh - STRIP).max(0.0)),
        w: right - x,
        h: STRIP,
    }
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The part of the screen `r` covers, from 0 to 1.
fn covers(r: Rect, (sw, sh): (f32, f32)) -> f32 {
    let along = |from: f32, len: f32, of: f32| ((from + len).min(of) - from.max(0.0)).max(0.0);
    along(r.x, r.w, sw) * along(r.y, r.h, sh) / (sw * sh).max(1.0)
}

/// Plugin `me`'s `frame` in line with where the pointer is, and only what the script may show of
/// one that is script `sc`'s.
pub(crate) fn settle(frame: &mut Frame, me: &str, sc: Option<&ScriptSlot>, shared: &Shared) {
    if let Some(sc) = sc {
        let hover = hovered(&shared.immediate, me);
        admit(frame, sc, shared.immediate_area, hover, shared.popouts);
    }
    for w in &mut frame.windows {
        w.away = match &shared.pointer_in {
            None => w.out,
            Some((plugin, hud)) => !w.out || plugin != me || *hud != hud_of(w.id),
        };
    }
}

/// Keep of `frame` what script `sc` may show on a screen of `screen`, each window's strip marked.
/// `hover` is the window under the pointer, where it is one of the script's; `popouts`, whether
/// one can stand in a window of its own here.
fn admit(
    frame: &mut Frame,
    sc: &ScriptSlot,
    screen: (f32, f32),
    hover: Option<u32>,
    popouts: bool,
) {
    let shown = |id: i64| -> Option<&Hud> {
        sc.huds
            .iter()
            .find(|h| h.id == id && h.shown && !sc.closed.contains(&id))
    };
    // The windows with no strip, and the lists and menus, never cover much between them.
    let (mut bare, mut lists) = (0.0, 0.0);
    let mut closes: Vec<(i64, Rect)> = Vec::new();
    frame.windows.retain_mut(|w| {
        let id = i64::from(w.id);
        w.solid = None;
        w.out = popouts && sc.out.contains(&hud_of(w.id));
        if id < PER_HUD {
            let Some(hud) = shown(id) else {
                return false;
            };
            if w.out {
                let strip = strip_out(w.rect, hud.frameless);
                w.solid = Some(strip);
                closes.push((id, close_of(strip)));
                return true;
            }
            let strip = strip_of(w.rect, screen, hud.frameless);
            if hud.frameless {
                bare += covers(w.rect, screen);
                if hover == Some(w.id) && w.captures.pointer {
                    w.solid = Some(strip);
                }
                return bare <= 0.5;
            }
            w.solid = Some(strip);
            closes.push((id, close_of(strip)));
            return true;
        }
        lists += covers(w.rect, screen);
        shown(id / PER_HUD).is_some() && covers(w.rect, screen) <= 0.25 && lists <= 0.5
    });
    frame.windows.retain(|w| {
        let of = i64::from(w.id) / PER_HUD;
        of == 0
            || !closes
                .iter()
                .any(|(id, c)| *id == of && overlap(*c, w.rect))
    });
}

impl PluginHost {
    /// Hide the scripts' windows while `covered`: Pyreal asks the player something, and nothing a
    /// script draws may stand over that.
    pub fn cover_script_windows(&mut self, covered: bool) {
        self.scripts_covered = covered;
    }

    /// Every running script's huds, each with its script's name.
    pub fn script_huds(&self) -> impl Iterator<Item = (&str, &Hud)> {
        let scripts = self
            .plugins
            .iter()
            .filter_map(|s| s.state.script.as_deref());
        scripts.flat_map(|sc| sc.huds.iter().map(|h| (sc.name.as_str(), h)))
    }

    /// The strips over the scripts' windows drawn now, back to front.
    #[must_use]
    pub fn script_strips(&self) -> Vec<ScriptStrip> {
        let (x, y) = self.shared.immediate.at();
        let mut out = Vec::new();
        for (plugin, frame) in self.immediate_frames() {
            let slot = self
                .plugins
                .iter()
                .find(|s| s.state.manifest.id.as_str() == plugin);
            let Some(sc) = slot.and_then(|s| s.state.script.as_deref()) else {
                continue;
            };
            for w in &frame.windows {
                let Some(rect) = w.solid else { continue };
                let hud = sc.huds.iter().find(|h| h.id == i64::from(w.id));
                let close = close_of(rect);
                let pops = self.shared.popouts && hud.is_some_and(|h| !h.no_pop_out);
                let pop = pops.then(|| pop_of(rect));
                out.push(ScriptStrip {
                    plugin: plugin.clone(),
                    window: w.id,
                    rect,
                    close,
                    over_close: !w.away && close.contains(x, y),
                    pop,
                    over_pop: !w.away && pop.is_some_and(|p| p.contains(x, y)),
                    out: w.out,
                    name: hud
                        .map(|h| h.title.as_ref().unwrap_or(&h.name).clone())
                        .unwrap_or_default(),
                    script: sc.name.clone(),
                });
            }
        }
        out
    }

    /// The part of a script window's strip under the pointer, no other window over it.
    fn strip_key_at(&self) -> Option<(String, u32, Key)> {
        let (x, y) = self.shared.immediate.at();
        let stack = self.drawn_stack();
        let script = |p: &str| {
            let of = |s: &&crate::Slot| s.state.manifest.id.as_str() == p;
            self.plugins.iter().find(of)?.state.script.as_deref()
        };
        for (plugin, (frame, textures)) in stack.iter().rev() {
            for w in frame.windows.iter().rev().filter(|w| !w.away) {
                let strip = w.solid.filter(|s| s.contains(x, y));
                if let Some((strip, sc)) = strip.zip(script(plugin)) {
                    let hud = sc.huds.iter().find(|h| h.id == i64::from(w.id));
                    let pops = self.shared.popouts && hud.is_some_and(|h| !h.no_pop_out);
                    let key = if close_of(strip).contains(x, y) {
                        Key::Close
                    } else if pops && pop_of(strip).contains(x, y) {
                        Key::Pop
                    } else {
                        Key::Bar
                    };
                    return Some((plugin.clone(), w.id, key));
                }
                if w.captures.pointer && w.drawn_at(x, y, textures) {
                    return None;
                }
            }
        }
        None
    }

    /// A button on the keys of the scripts' strips, which no script hears of: whether it was on
    /// one.
    pub(crate) fn script_strip_button(&mut self, button: Button, down: bool) -> bool {
        if button != Button::Left {
            return false;
        }
        if down {
            // A press already held by a window stays that window's.
            self.close_held = match self.shared.immediate.held() {
                Some(_) => None,
                None => self.strip_key_at().filter(|(_, _, key)| *key != Key::Bar),
            };
            return self.close_held.is_some();
        }
        let Some(pressed) = self.close_held.take() else {
            return false;
        };
        if self.strip_key_at().as_ref() == Some(&pressed) {
            let (plugin, window, key) = pressed;
            let hud = (plugin, i64::from(window));
            if key == Key::Close {
                self.close_script_window(&hud.0, hud.1);
            } else {
                self.pop_script_window(&hud, None);
            }
        }
        true
    }

    /// Whether a script's window can go in a window of its own here.
    pub fn offer_script_popouts(&mut self, offered: bool) {
        if self.shared.popouts != offered {
            self.shared.popouts = offered;
            self.shared.pointer_in = None;
            self.settle_script_windows();
        }
    }

    /// Put `hud` in a window of its own (`out`) or back in the game's; the other of the two when
    /// not said.
    pub fn pop_script_window(&mut self, hud: &HudOf, out: Option<bool>) {
        let Some((sc, h)) = self.hud_mut(hud) else {
            return;
        };
        let out = out.unwrap_or(!sc.out.contains(&hud.1)) && !h.no_pop_out;
        if out {
            sc.out.insert(hud.1);
        } else {
            sc.out.remove(&hud.1);
        }
        let (script, name) = (sc.name.clone(), h.name);
        if let Some(s) = self.scripts.as_deref_mut() {
            s.place_hud(&script, &name, out, None);
        }
        self.keep_scripts();
        self.shared.pointer_in = None;
        self.settle_script_windows();
    }

    fn hud_mut(&mut self, hud: &HudOf) -> Option<(&mut ScriptSlot, Hud)> {
        let mut slots = self.plugins.iter_mut();
        let slot = slots.find(|s| s.state.manifest.id.as_str() == hud.0)?;
        let sc = slot.state.script.as_deref_mut()?;
        let h = sc.huds.iter().find(|h| h.id == hud.1)?.clone();
        Some((sc, h))
    }

    /// The scripts' huds shown in windows of their own now.
    #[must_use]
    pub fn script_popouts(&self) -> Vec<ScriptPopout> {
        let (sw, sh) = self.shared.immediate_area;
        let mut out = Vec::new();
        for (plugin, frame) in self.immediate_frames() {
            let mut slots = self.plugins.iter();
            let slot = slots.find(|s| s.state.manifest.id.as_str() == plugin);
            let Some(sc) = slot.and_then(|s| s.state.script.as_deref()) else {
                continue;
            };
            for w in frame.windows.iter().filter(|w| w.out) {
                let hud = sc.huds.iter().find(|h| h.id == i64::from(w.id));
                let Some((hud, strip)) = hud.zip(w.solid) else {
                    continue;
                };
                let of = frame.windows.iter().filter(|l| hud_of(l.id) == hud.id);
                let area = of.map(|l| l.rect).fold(strip, both);
                let shown = hud.title.as_ref().unwrap_or(&hud.name);
                out.push(ScriptPopout {
                    hud: (plugin.clone(), hud.id),
                    title: if shown.eq_ignore_ascii_case(&sc.name) {
                        shown.clone()
                    } else {
                        format!("{shown} ({})", sc.name)
                    },
                    // Never larger than the game's window.
                    area: Rect {
                        w: area.w.min(sw).max(1.0),
                        h: area.h.min(sh).max(1.0),
                        ..area
                    },
                    corner: (strip.x, strip.y),
                    at: self
                        .scripts
                        .as_deref()
                        .and_then(|s| s.hud_place(&sc.name, &hud.name)),
                });
            }
        }
        out
    }

    /// The windows of its script's `frame` that `hud`'s own window shows: itself, then its lists.
    pub fn popout_windows<'a>(
        &self,
        frame: &'a Frame,
        hud: &HudOf,
    ) -> impl Iterator<Item = &'a Window> {
        let id = hud.1;
        frame.windows.iter().filter(move |w| hud_of(w.id) == id)
    }

    /// `hud`'s own window stands at `at` on the desktop, to open there again.
    pub fn script_popout_stands(&mut self, hud: &HudOf, at: (i32, i32)) {
        let Some((script, name)) = self.hud_mut(hud).map(|(sc, h)| (sc.name.clone(), h.name))
        else {
            return;
        };
        if let Some(s) = self.scripts.as_deref_mut() {
            if s.hud_place(&script, &name) != Some(at) {
                s.place_hud(&script, &name, true, Some(at));
            }
        }
    }

    /// The window the pointer goes to from here on: `hud`'s own, or the game's.
    pub(crate) fn pointer_goes_to(&mut self, hud: Option<&HudOf>) {
        if self.shared.pointer_in.as_ref() != hud {
            self.shared.pointer_in = hud.cloned();
            self.settle_script_windows();
        }
    }

    /// The pointer moved to `(x, y)`, in the plugins' logical pixels, in `hud`'s own window.
    pub fn script_popout_pointer(&mut self, hud: &HudOf, x: f32, y: f32) {
        self.pointer_goes_to(Some(hud));
        self.route_immediate(|r, st| r.moved(st, x, y));
        self.settle_script_windows();
    }

    /// The pointer left `hud`'s own window.
    pub fn script_popout_left(&mut self, hud: &HudOf) {
        if self.shared.pointer_in.as_ref() == Some(hud) {
            self.immediate_pointer_left();
        }
    }

    /// A button on `hud`'s own window, where the pointer was last there: whether the player took
    /// hold of its strip, so the window moves with the pointer.
    pub fn script_popout_button(&mut self, hud: &HudOf, button: Button, down: bool) -> bool {
        if self.shared.pointer_in.as_ref() != Some(hud) {
            return false;
        }
        let bar = matches!(self.strip_key_at(), Some((_, _, Key::Bar)));
        if down && button == Button::Left && bar && self.shared.immediate.held().is_none() {
            return true;
        }
        self.immediate_button(button, down);
        false
    }

    /// The window system closes `hud`'s own window, as its close button does.
    pub fn script_popout_closed(&mut self, hud: &HudOf) {
        self.close_script_window(&hud.0, hud.1);
    }

    /// Take window `hud` of script `plugin` off the screen at once and tell the script. It stays
    /// off until the script lists it hidden and then shown again, or the player shows it.
    fn close_script_window(&mut self, plugin: &str, hud: i64) {
        for s in &mut self.plugins {
            if s.state.manifest.id.as_str() != plugin {
                continue;
            }
            if let Some(sc) = s.state.script.as_deref_mut() {
                sc.closed.insert(hud);
                if let Some(h) = sc.huds.iter_mut().find(|h| h.id == hud) {
                    h.shown = false;
                }
            }
        }
        self.settle_script_windows();
        let e = Event::new(HUD, Value::map().with("id", hud).with("show", false));
        self.told.push_back((plugin.to_owned(), e));
    }

    /// Bring the scripts' windows in line with where the pointer is and what the player closed.
    pub(crate) fn settle_script_windows(&mut self) {
        for s in &mut self.plugins {
            let state = &mut s.state;
            if let Some(frame) = state.immediate.as_mut() {
                let me = state.manifest.id.as_str();
                settle(frame, me, state.script.as_deref(), &self.shared);
            }
        }
    }
}

/// The window of plugin `me` under the pointer.
fn hovered(router: &pyreal_plugin_immediate::Router, me: &str) -> Option<u32> {
    let t = router.hover().filter(|t| t.plugin == me)?;
    Some(t.window)
}

impl ScriptSlot {
    /// The huds as the script lists them now: one the player closed is let back once the script
    /// has hidden it itself, and a new one stands where it did when the script last ran.
    pub(crate) fn list_huds(&mut self, huds: Vec<Hud>) {
        self.closed
            .retain(|id| huds.iter().any(|h| h.id == *id && h.shown));
        for h in &huds {
            let new = !self.huds.iter().any(|o| o.id == h.id);
            if new && self.kept_out.contains(&h.name) {
                self.out.insert(h.id);
            }
        }
        self.out
            .retain(|id| huds.iter().any(|h| h.id == *id && !h.no_pop_out));
        self.huds = huds;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f32, f32) = (1000.0, 800.0);

    fn window(id: u32, rect: [f32; 4]) -> Window {
        let [x, y, w, h] = rect;
        Window {
            id,
            rect: Rect { x, y, w, h },
            captures: pyreal_plugin_immediate::Captures {
                pointer: true,
                ..Default::default()
            },
            cursor: pyreal_plugin_immediate::Cursor::Arrow,
            text_rect: None,
            solid: None,
            out: false,
            away: false,
            lists: Vec::new(),
        }
    }

    fn hud(id: i64, frameless: bool) -> Hud {
        Hud {
            id,
            name: "Hud".into(),
            title: None,
            shown: true,
            bar: true,
            frameless,
            no_pop_out: false,
            error: None,
        }
    }

    fn kept(huds: Vec<Hud>, windows: Vec<Window>, hover: Option<u32>) -> Vec<(u32, bool)> {
        let sc = ScriptSlot {
            huds,
            ..ScriptSlot::default()
        };
        let mut frame = Frame { windows };
        admit(&mut frame, &sc, SCREEN, hover, false);
        let of = frame.windows.iter();
        of.map(|w| (w.id, w.solid.is_some())).collect()
    }

    #[test]
    fn every_window_with_a_frame_has_a_strip_within_reach() {
        for r in [
            [-500.0, -90.0, 300.0, 200.0],
            [990.0, 795.0, 300.0, 200.0],
            [10.0, 10.0, 1.0, 1.0],
            [-50.0, -50.0, 5000.0, 5000.0],
        ] {
            let w = window(1, r);
            let c = close_of(strip_of(w.rect, SCREEN, false));
            assert!(
                c.x >= 0.0 && c.y >= 0.0 && c.x + c.w <= SCREEN.0 && c.y + c.h <= SCREEN.1,
                "{r:?} {c:?}"
            );
        }
        let one = vec![window(1, [0.0, 0.0, 5000.0, 5000.0])];
        assert_eq!(kept(vec![hud(1, false)], one, None), [(1, true)]);
    }

    #[test]
    fn a_window_without_a_frame_stays_small_and_shows_its_strip_under_the_pointer() {
        let small = || vec![window(1, [10.0, 50.0, 100.0, 100.0])];
        assert_eq!(kept(vec![hud(1, true)], small(), None), [(1, false)]);
        assert_eq!(kept(vec![hud(1, true)], small(), Some(1)), [(1, true)]);
        let most = vec![window(1, [0.0, 0.0, 1000.0, 500.0])];
        assert!(kept(vec![hud(1, true)], most, None).is_empty());
        // Nor may two of them together.
        let two = vec![
            window(1, [0.0, 0.0, 1000.0, 300.0]),
            window(2, [0.0, 300.0, 1000.0, 300.0]),
        ];
        assert_eq!(
            kept(vec![hud(1, true), hud(2, true)], two, None),
            [(1, false)]
        );
    }

    #[test]
    fn lists_go_with_their_window_and_never_over_its_close_button() {
        let at = |id, r| vec![window(1, [100.0, 100.0, 200.0, 200.0]), window(id, r)];
        let list = [120.0, 180.0, 100.0, 100.0];
        let huds = || vec![hud(1, false)];
        assert_eq!(kept(huds(), at(1001, list), None).len(), 2);
        assert_eq!(kept(huds(), at(2001, list), None).len(), 1, "no such hud");
        assert_eq!(kept(huds(), at(7, list), None).len(), 1, "not listed");
        let close = [280.0, 90.0, 100.0, 100.0];
        assert_eq!(kept(huds(), at(1001, close), None).len(), 1);
        let huge = [0.0, 200.0, 1000.0, 600.0];
        assert_eq!(kept(huds(), at(1001, huge), None).len(), 1);
        assert!(kept(Vec::new(), at(1001, list), None).is_empty());
    }
}
