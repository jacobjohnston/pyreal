//! The plugins' windows of their own drawing: each frame the host is told the area they are drawn
//! in, their textures are uploaded or let go as the host says they changed, and their frames
//! become overlay items, drawn over Horizon's own windows.

use std::collections::BTreeMap;

use crate::present::ClientPresentation;
use pyreal_client_contract::overlay::{OverlayItem, OverlaySpace, OverlayTexture};
use pyreal_client_contract::window::{PopoutEvent, PopoutRequest, PopoutWindow};
use pyreal_horizon::ui::panels::lua_window::ScriptPane;
use pyreal_plugin_host::immediate::{Button, Rect};
use pyreal_plugin_host::scripts::HudOf;
use pyreal_plugin_host::PluginHost;
use pyreal_plugin_immediate::lower::{self, Screen};
use pyreal_primitives::num::to_i32;
use pyreal_primitives::{TextureData, TextureFormat};

/// The overlay keys the plugins' textures are uploaded under, apart from every other part of the
/// shell's.
const KEY_BASE: u64 = 0x494D_4D00_0000_0000;

/// What the shell keeps of the plugins' own windows from one frame to the next.
#[derive(Debug, Default)]
pub(crate) struct ImmediateHost {
    /// Each plugin's texture, by its id, as the overlay key it is uploaded under.
    keys: BTreeMap<(String, u32), u64>,
    next: u64,
    /// This frame's windows as overlay items, the first plugin's first, each plugin's in the
    /// order it drew them.
    pub items: Vec<OverlayItem>,
    /// Where in [`Self::items`] each script window's strip goes: after its window.
    strips_at: Vec<usize>,
    /// The scripts' windows out of the game's, by the number the window host knows each by.
    outs: BTreeMap<u32, Out>,
    next_out: u32,
}

/// A script's window out of the game's.
#[derive(Debug)]
struct Out {
    hud: HudOf,
    /// The part of the plugins' area it shows, as last drawn, at this many of its pixels to one.
    area: Rect,
    scale: f32,
    /// The hud's own corner in it, as last drawn.
    corner: (f32, f32),
    /// The player took hold of its strip.
    moving: bool,
}

/// A texture's RGBA as the device's BGRA.
fn bgra(t: &pyreal_plugin_immediate::Texture) -> TextureData {
    let mut px = t.rgba.clone();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    TextureData {
        width: t.width,
        height: t.height,
        format: TextureFormat::Bgra8,
        levels: vec![px],
    }
}

impl ImmediateHost {
    /// This frame's share: the host told the screen `size` (in its pixels, one to one with the
    /// plugins' logical pixels), and the frames lowered into [`Self::items`]; answers the textures
    /// to upload (with their pixels) and to let go (with none), for [`Self::apply`].
    pub fn frame(
        &mut self,
        host: &mut PluginHost,
        size: (u32, u32),
    ) -> Vec<(OverlayTexture, Option<TextureData>)> {
        let (w, h) = size;
        host.set_immediate_screen(f64::from(w), f64::from(h), 1.0);
        let mut changes = Vec::new();
        let (keys, next) = (&mut self.keys, &mut self.next);
        host.take_immediate_textures(&mut |plugin, id, t| match t {
            Some(t) => {
                let key = *keys.entry((plugin.to_owned(), id)).or_insert_with(|| {
                    *next += 1;
                    KEY_BASE + *next
                });
                changes.push((local(key), Some(bgra(t))));
            }
            None => {
                if let Some(key) = keys.remove(&(plugin.to_owned(), id)) {
                    changes.push((local(key), None));
                }
            }
        });
        let screen = Screen {
            width: w,
            height: h,
            scale: 1.0,
            origin: (0.0, 0.0),
        };
        self.items.clear();
        self.strips_at.clear();
        for (plugin, frame) in host.immediate_frames() {
            let texture = |id| keys.get(&(plugin.clone(), id)).map(|k| local(*k));
            for w in frame.windows.iter().filter(|w| !w.out) {
                self.items.extend(lower::window(w, screen, &texture));
                if w.solid.is_some() {
                    self.strips_at.push(self.items.len());
                }
            }
        }
        changes
    }

    /// What the player did to the scripts' windows out of the game's, and where each stands.
    pub fn hear(
        &mut self,
        host: &mut PluginHost,
        events: Vec<(u32, PopoutEvent)>,
        windows: &[PopoutWindow],
    ) {
        for (n, event) in events {
            let Some(out) = self.outs.get_mut(&n) else {
                continue;
            };
            let hud = &out.hud;
            match event {
                PopoutEvent::PointerMoved { x, y } => {
                    #[allow(clippy::cast_possible_truncation)] // a window's pixels
                    let (x, y) = (x as f32 / out.scale, y as f32 / out.scale);
                    host.script_popout_pointer(hud, x + out.area.x, y + out.area.y);
                }
                PopoutEvent::PointerLeft => host.script_popout_left(hud),
                PopoutEvent::Button { button, pressed } => {
                    let button = match button {
                        0 => Button::Left,
                        1 => Button::Right,
                        _ => Button::Middle,
                    };
                    out.moving |= host.script_popout_button(hud, button, pressed);
                }
                PopoutEvent::Wheel { notches } => {
                    host.immediate_wheel(notches);
                }
                PopoutEvent::CloseRequested => host.script_popout_closed(hud),
                // Nothing can be drawn on it: it goes back in the game's window.
                PopoutEvent::Refused => host.pop_script_window(hud, Some(false)),
                PopoutEvent::Focused => {}
                PopoutEvent::Unfocused => host.immediate_unfocused(),
            }
        }
        for w in windows.iter().filter(|w| w.shown) {
            if let Some((out, at)) = self.outs.get(&w.id).zip(w.at) {
                host.script_popout_stands(&out.hud, at);
            }
        }
    }

    /// The scripts' windows out of the game's, drawn for the windows the host has for them: after
    /// [`Self::frame`].
    pub fn panes(&mut self, host: &PluginHost, windows: &[PopoutWindow]) -> Vec<ScriptPane> {
        let popouts = host.script_popouts();
        self.outs
            .retain(|_, o| popouts.iter().any(|p| p.hud == o.hud));
        let frames = host.immediate_frames();
        let strips = host.script_strips();
        let mut panes = Vec::new();
        for p in popouts {
            let corner = (p.corner.0 - p.area.x, p.corner.1 - p.area.y);
            let known = self.outs.iter().find(|(_, o)| o.hud == p.hud);
            let n = known.map_or_else(
                || {
                    self.next_out += 1;
                    pyreal_horizon::runtime::SCRIPT_PANES + self.next_out
                },
                |(n, _)| *n,
            );
            let window = windows.iter().find(|w| w.id == n).cloned();
            #[allow(clippy::cast_possible_truncation)] // a screen's scale
            let scale = window.as_ref().map_or(1.0, |w| w.pixels_per_unit as f32);
            let out = self.outs.entry(n).or_insert_with(|| Out {
                hud: p.hud.clone(),
                area: p.area,
                scale,
                corner,
                moving: false,
            });
            // A list opened over its left or top makes room there, and the hud stays where it is.
            let shift = |was: f32, now: f32| to_i32(((was - now) * scale).round());
            let shift = (shift(out.corner.0, corner.0), shift(out.corner.1, corner.1));
            (out.area, out.scale, out.corner) = (p.area, scale, corner);
            let own = |s: &&pyreal_plugin_host::scripts::ScriptStrip| {
                s.plugin == p.hud.0 && i64::from(s.window) == p.hud.1
            };
            let Some(strip) = strips.iter().find(own).cloned() else {
                continue;
            };
            let origin = (p.area.x, p.area.y);
            let (mut under, mut over) = (Vec::new(), Vec::new());
            let frame = frames.iter().find(|(id, _)| *id == p.hud.0);
            if let Some((frame, w)) = frame.map(|(_, f)| f).zip(window.as_ref()) {
                let screen = Screen {
                    width: w.size.0,
                    height: w.size.1,
                    scale,
                    origin,
                };
                let of = |id| self.keys.get(&(p.hud.0.clone(), id)).map(|k| local(*k));
                for drawn in host.popout_windows(frame, &p.hud) {
                    let items = lower::window(drawn, screen, &of);
                    if i64::from(drawn.id) == p.hud.1 {
                        under.extend(items);
                    } else {
                        over.extend(items);
                    }
                }
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: at most the game window's pixels, and at least one.
            let size = (p.area.w.ceil() as u32, p.area.h.ceil() as u32);
            panes.push(ScriptPane {
                request: PopoutRequest {
                    id: n,
                    title: p.title,
                    size,
                    at: p.at,
                    moving: std::mem::take(&mut out.moving),
                    shift,
                },
                window,
                under,
                over,
                strip: super::scripts::strip_view(strip, origin, scale),
                scale,
            });
        }
        panes
    }

    /// Lay each script window's strip over it: `strips` in the windows' order.
    pub fn lay_strips(&mut self, strips: Vec<Vec<OverlayItem>>) {
        for (at, strip) in std::mem::take(&mut self.strips_at)
            .into_iter()
            .zip(strips)
            .rev()
        {
            self.items.splice(at..at, strip);
        }
    }

    /// Upload or let go what [`Self::frame`] said changed.
    pub fn apply(
        changes: Vec<(OverlayTexture, Option<TextureData>)>,
        present: &mut dyn ClientPresentation,
    ) {
        for (key, data) in changes {
            match data {
                Some(d) => {
                    if let Err(e) = present.overlay_upload(key, &d) {
                        tracing::debug!("a plugin's texture would not upload: {e}");
                    }
                }
                None => {
                    let _ = present.overlay_release(key);
                }
            }
        }
    }
}

fn local(key: u64) -> OverlayTexture {
    OverlayTexture {
        space: OverlaySpace::Local,
        key,
    }
}

/// A key's name as the plugins know it, from its virtual-key number.
fn key_name(vk: usize) -> Option<String> {
    let named = match vk {
        0x08 => "backspace",
        0x09 => "tab",
        0x0D => "enter",
        0x10 | 0xA0 | 0xA1 => "shift",
        0x11 | 0xA2 | 0xA3 => "ctrl",
        0x12 | 0xA4 | 0xA5 => "alt",
        0x1B => "escape",
        0x20 => "space",
        0x21 => "page_up",
        0x22 => "page_down",
        0x23 => "end",
        0x24 => "home",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x2D => "insert",
        0x2E => "delete",
        0x30..=0x39 | 0x41..=0x5A => {
            return char::from_u32(u32::try_from(vk).ok()?)
                .map(|c| c.to_ascii_lowercase().to_string());
        }
        0x60..=0x69 => return Some(format!("keypad_{}", vk - 0x60)),
        0x70..=0x87 => return Some(format!("f{}", vk - 0x6F)),
        _ => return None,
    };
    Some(named.to_owned())
}

/// One of the window's events, offered to the plugins' windows of their own drawing before the
/// interface sees it, while they are drawn: whether they keep it from the game. The pointer goes
/// to the frontmost of them under it that takes it; keys and typed text to the one with the focus
/// while it takes them; the paste keystroke, while one takes text, reads the clipboard and pastes
/// into it. The pointer's moves and keys let go reach the game too: it draws the pointer, and may
/// have seen a key go down before a window took the keyboard. While the windows are not drawn,
/// they take nothing.
pub(super) fn route<H: crate::platform::host::Host>(
    cx: &mut super::Cx<'_, H>,
    shell: &mut super::ClientShell<H>,
    event: &pyreal_input::host::HostEvent,
) -> bool {
    use pyreal_input::host::HostEvent;
    use pyreal_input::keys::MouseButton;
    use pyreal_plugin_immediate::{Button, Mods};
    if let HostEvent::KeyboardInput { key, pressed, .. } = event {
        let m = &mut shell.plugins.modifiers;
        match key.virtual_key {
            0x11 | 0xA2 | 0xA3 => m.0 = *pressed,
            0x10 | 0xA0 | 0xA1 => m.1 = *pressed,
            0x12 | 0xA4 | 0xA5 => m.2 = *pressed,
            _ => {}
        }
    }
    let (ctrl, shift, alt) = shell.plugins.modifiers;
    if let HostEvent::MouseInput {
        button: MouseButton::Left,
        pressed,
    } = event
    {
        shell.plugins.drag.left_down = *pressed;
    }
    if let HostEvent::CursorMoved { x, y } = event {
        #[allow(clippy::cast_possible_truncation)] // screen pixels
        let at = (*x as f32, *y as f32);
        shell.plugins.pointer = at;
    }
    let Some(host) = super::plugins::host_mut(cx) else {
        return false;
    };
    if shell.host_hides_ui || shell.horizon.ui.is_none() {
        // The game's window losing the focus still lets go of what a window held.
        if let HostEvent::Focused(false) = event {
            host.immediate_unfocused();
        }
        return false;
    }
    match event {
        // The game still follows the pointer, to draw it.
        HostEvent::CursorMoved { .. } => {
            let at = shell.plugins.pointer;
            host.immediate_pointer_moved(at.0, at.1);
            false
        }
        HostEvent::CursorLeft => {
            host.immediate_pointer_left();
            false
        }
        HostEvent::Focused(false) => {
            host.immediate_unfocused();
            false
        }
        // What the pointer carries is dropped as the left button comes up.
        HostEvent::MouseInput {
            button: MouseButton::Left,
            pressed: false,
        } => shell.drag_released(host),
        HostEvent::MouseInput { button, pressed } => {
            let button = match button {
                MouseButton::Left => Button::Left,
                MouseButton::Right => Button::Right,
                MouseButton::Middle => Button::Middle,
                _ => return false,
            };
            host.immediate_button(button, *pressed)
        }
        HostEvent::MouseWheel { notches } => host.immediate_wheel(*notches),
        HostEvent::KeyboardInput { key, pressed, text } => {
            let vk = key.virtual_key;
            // The paste keystroke reads the clipboard for a window that takes text.
            let paste = *pressed && ((ctrl && vk == 0x56) || (shift && vk == 0x2D));
            if paste && host.immediate_wants_paste() {
                use crate::clipboard::HostClipboard;
                let text = shell.shared.host_clipboard.get_text().ok().flatten();
                let Some(host) = super::plugins::host_mut(cx) else {
                    return true;
                };
                host.immediate_paste(text.as_deref().unwrap_or(""));
                return true;
            }
            let mods = Mods { ctrl, shift, alt };
            let taken = key_name(vk).is_some_and(|name| host.immediate_key(&name, *pressed, mods))
                // A key let go reaches the game too, which may have seen it go down.
                && *pressed;
            let typed = match text {
                Some(t) if *pressed && !ctrl && !alt => host.immediate_text(t),
                _ => false,
            };
            taken || typed
        }
        _ => false,
    }
}
