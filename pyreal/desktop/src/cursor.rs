//! The cursor: the client shell's cursor state ([`pyreal_client_shell::cursor`], re-exported
//! here) over the desktop's cursor images, and the window's hold on the pointer during a camera
//! drag ([`desktop_pointer`]).
//!
//! A cursor image is the window system's own cursor, made from the dat surface's 32x32 icon drawn
//! smoothed at the interface's scale ([`cursor_side`]) and installed as the window's pointer, on every
//! desktop platform: Windows, macOS, X11 and Wayland.
//! Building one needs no window, which is why a headless run still builds them; installing one
//! needs the window, which a headless run does not have.

use std::collections::HashMap;
use std::rc::Weak;

use crate::platform::window::{
    cursor_picture, cursor_side, cursor_window, DesktopWindow, HostCursor,
};
use pyreal_codecs::cursor::IconBits;

pub use pyreal_client_shell::cursor::*;
use pyreal_client_shell::pointer::HostPointer;

/// The desktop's cursor images, put on the window whose handle is `window`.
#[must_use]
pub fn desktop_cursor_images(window: Option<isize>) -> Box<dyn CursorImages> {
    Box::new(WindowCursors::new(window.and_then(cursor_window)))
}

/// The dat cursors as the window system's cursors, put on the window.
///
/// Each cursor is made the first time it is installed at the size in effect, and kept until the
/// size changes, one per did and hotspot, and freed with these images.
struct WindowCursors {
    /// `None` under `--headless`; a window that has since closed does not upgrade.
    window: Option<Weak<DesktopWindow>>,
    /// The icons built, by what the icon builder was given, to make cursors from at any size.
    // ORDER-OK: a cache, only ever looked up.
    icons: HashMap<CursorKey, IconBits>,
    /// Every cursor made at [`Self::side`].
    // ORDER-OK: a cache, only ever looked up.
    made: HashMap<CursorKey, HostCursor>,
    /// The side of the cursors' pictures, in pixels ([`cursor_side`]).
    side: u32,
}

impl WindowCursors {
    fn new(window: Option<Weak<DesktopWindow>>) -> Self {
        Self {
            window,
            icons: HashMap::new(),
            made: HashMap::new(),
            side: pyreal_codecs::cursor::CURSOR_EXTENT,
        }
    }

    /// The cursor for `key`, made from its icon the first time it is asked for at this size.
    fn cursor(&mut self, window: &DesktopWindow, key: CursorKey) -> Option<HostCursor> {
        if let Some(made) = self.made.get(&key) {
            return Some(made.clone());
        }
        let picture = match cursor_picture(
            self.icons.get(&key)?,
            self.side,
            window.cursor_premultiplied(),
        ) {
            Ok(picture) => picture,
            Err(e) => {
                tracing::warn!(
                    "cursor ({}, {}, {:#010X}) at {} pixels: {e}",
                    key.1,
                    key.2,
                    key.0 .0,
                    self.side
                );
                return None;
            }
        };
        let made = window.make_cursor(picture)?;
        self.made.insert(key, made.clone());
        Some(made)
    }
}

impl CursorImages for WindowCursors {
    fn build(&mut self, key: CursorKey, bits: &IconBits) -> bool {
        match cursor_picture(bits, pyreal_codecs::cursor::CURSOR_EXTENT, false) {
            Ok(_) => {
                self.icons.insert(key, bits.clone());
                true
            }
            Err(e) => {
                tracing::warn!("cursor ({}, {}, {:#010X}): {e}", key.1, key.2, key.0 .0);
                false
            }
        }
    }

    fn install(&mut self, key: CursorKey) -> Option<CursorInstall> {
        let icon = self.icons.contains_key(&key);
        let window = self.window.as_ref().and_then(Weak::upgrade);
        let mut took = false;
        if let Some(window) = &window {
            if let Some(cursor) = self.cursor(window, key) {
                window.set_cursor(&cursor);
                took = true;
            }
        }
        Some(CursorInstall {
            window: window.is_some(),
            icon,
            took,
        })
    }

    /// The window's display scale is read now too, so a move to another monitor is followed.
    fn set_scale(&mut self, scale: f32, size: f32) -> bool {
        let Some(window) = self.window.as_ref().and_then(Weak::upgrade) else {
            return false;
        };
        let side = cursor_side(
            scale,
            size,
            window.scale_factor(),
            cfg!(target_os = "macos"),
        );
        if side == self.side {
            return false;
        }
        tracing::debug!("cursors drawn {side} pixels square");
        self.side = side;
        self.made.clear();
        true
    }
}

/// The desktop's hold on the pointer during a camera drag, on the window whose handle is
/// `window`: see [`DesktopWindow::hold_pointer`].
#[must_use]
pub fn desktop_pointer(window: Option<isize>) -> Box<dyn HostPointer> {
    Box::new(WindowPointer(window.and_then(cursor_window)))
}

/// The pointer held by the window, while it is open; `None` under `--headless`, which holds
/// nothing.
struct WindowPointer(Option<Weak<DesktopWindow>>);

impl HostPointer for WindowPointer {
    fn capture(&mut self, at: (f64, f64)) -> bool {
        self.0
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|window| window.hold_pointer(at))
    }

    fn release(&mut self, at: (f64, f64)) {
        if let Some(window) = self.0.as_ref().and_then(Weak::upgrade) {
            window.let_pointer_go(Some(at));
        }
    }

    fn keep_on_screen(&mut self, keep: bool) {
        if let Some(window) = self.0.as_ref().and_then(Weak::upgrade) {
            window.keep_pointer_on_game_screen(keep);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_primitives::DataId;

    /// A 16x16 opaque cursor with its hotspot at `hot`.
    fn bits(hot: (u32, u32)) -> pyreal_codecs::cursor::IconBits {
        pyreal_codecs::cursor::build(16, 16, &[[0x10, 0x20, 0x30, 0xFF]; 256], hot.0, hot.1)
            .expect("16x16 fits")
    }

    const DEFAULT: CursorKey = (DataId(0x0600_4D6E), 0, 0);

    /// Without a window a cursor is built and kept, and installing it reports that there is no
    /// window to put it on: what a headless run counts.
    #[test]
    fn without_a_window_a_cursor_is_built_and_not_installed() {
        let mut images = desktop_cursor_images(None);
        assert!(images.build(DEFAULT, &bits((0, 0))));
        assert_eq!(
            images.install(DEFAULT),
            Some(CursorInstall {
                window: false,
                icon: true,
                took: false,
            })
        );
        let other = (DataId(0x0600_4D72), 14, 14);
        assert_eq!(
            images.install(other),
            Some(CursorInstall {
                window: false,
                icon: false,
                took: false,
            }),
            "nothing was built for it"
        );
    }

    /// A handle no window on this thread has finds no window.
    #[test]
    fn a_handle_of_no_open_window_finds_none() {
        assert!(cursor_window(0x1234).is_none());
    }

    /// A cursor is built at either hotspot the client pushes, and at one past the 32x32 image,
    /// which is held to its edge rather than refused (`picture_hotspot`).
    #[test]
    fn a_hotspot_is_carried_and_one_outside_the_image_is_held_to_its_edge() {
        let mut images = WindowCursors::new(None);
        for (x, y) in [(0_i32, 0_i32), (14, 14), (40, 3)] {
            let key = (DataId(0x0600_4D72), x, y);
            let hot = (x.unsigned_abs(), y.unsigned_abs());
            assert!(images.build(key, &bits(hot)), "{hot:?}");
        }
        assert_eq!(images.icons.len(), 3);
    }
}
