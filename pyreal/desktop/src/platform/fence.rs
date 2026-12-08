//! Keeping the pointer on the game's screen while the window is full screen.
//!
//! A full-screen window on one monitor of several leaves the pointer free to wander onto the
//! others, where a click lands in another program and takes the game out of the foreground. While
//! the window is full screen and the active one, it keeps the pointer inside itself, as other
//! games do: through the window system's confinement (`CursorGrabMode::Confined`), `ClipCursor` on
//! Windows, a pointer grab on X11 and a pointer constraint on Wayland. macOS has no confinement,
//! so there the window puts the pointer back at its edge whenever it leaves (`WARPS_BACK`,
//! `back_inside`), as SDL does for a game that grabs the mouse on a Mac.
//!
//! The pointer is let go whenever another window may need it: when the window loses the focus or
//! is minimised, before the system's own message box, while a camera drag holds the pointer its
//! own way, and while a panel is popped out into a window of its own, which may stand on another
//! monitor. The player can turn it off with Keep Pointer on Game Screen.

use std::time::{Duration, Instant};

/// Whether the window keeps the pointer inside it by putting it back when it leaves, the window
/// system having no confinement: on macOS.
pub(super) const WARPS_BACK: bool = cfg!(target_os = "macos");

/// How long after the window system refused to keep the pointer in the window it is asked again.
pub(super) const RETRY: Duration = Duration::from_secs(1);

/// The window's client area, its top-left on the desktop (where the window system says) and its
/// size, in the window system's pixels.
pub(super) type Area = (Option<(i32, i32)>, (u32, u32));

/// Whether the window keeps the pointer inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Fence {
    /// It does not.
    #[default]
    Off,
    /// It does, around the area it covered when it was asked.
    On(Area),
    /// The window system refused at this time.
    Refused(Instant),
}

/// What the window is to do about the fence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FenceStep {
    /// Nothing.
    Keep,
    /// Ask the window system to keep the pointer inside it, around the area it covers now.
    Put,
    /// Ask the window system to let the pointer go.
    Lift,
    /// Forget a refusal: there is nothing to keep the pointer in.
    Forget,
}

/// What the window is like now, as the fence goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(super) struct Now {
    /// The player keeps the pointer on the game's screen (Keep Pointer on Game Screen).
    pub chosen: bool,
    pub full_screen: bool,
    pub focused: bool,
    /// A camera drag holds the pointer its own way.
    pub held: bool,
    /// A panel is popped out into a window of its own.
    pub popped_out: bool,
}

impl Now {
    /// Whether the pointer is to be kept inside the window.
    pub(super) const fn wants_fence(self) -> bool {
        self.chosen && self.full_screen && self.focused && !self.held && !self.popped_out
    }
}

/// What to do about the fence `fence` when the window is as `now` says, covering `area`.
///
/// A fence is put again when the window's area has changed, since Windows clips the pointer to
/// the rectangle it was given; and every time on Windows (`each_time`), where the system may drop
/// the clip on its own and putting back the clip it already has costs nothing.
pub(super) fn fence_step(
    fence: Fence,
    now: Now,
    area: Area,
    each_time: bool,
    at: Instant,
) -> FenceStep {
    match (now.wants_fence(), fence) {
        (false, Fence::Off) => FenceStep::Keep,
        (false, Fence::On(_)) => FenceStep::Lift,
        (false, Fence::Refused(_)) => FenceStep::Forget,
        (true, Fence::Off) => FenceStep::Put,
        (true, Fence::On(was)) if was != area || each_time => FenceStep::Put,
        (true, Fence::On(_)) => FenceStep::Keep,
        (true, Fence::Refused(when)) if at.duration_since(when) >= RETRY => FenceStep::Put,
        (true, Fence::Refused(_)) => FenceStep::Keep,
    }
}

/// Where to put the pointer back inside a window `size` pixels across and down, from `at` in
/// its pixels: the nearest point inside, or `None` when it is inside already.
pub(super) fn back_inside(at: (f64, f64), size: (u32, u32)) -> Option<(f64, f64)> {
    let inside = |v: f64, side: u32| v.clamp(0.0, f64::from(side.max(1) - 1));
    let to = (inside(at.0, size.0), inside(at.1, size.1));
    (to != at).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Now = Now {
        chosen: true,
        full_screen: true,
        focused: true,
        held: false,
        popped_out: false,
    };
    const AREA: Area = (Some((0, 0)), (2560, 1440));

    /// The pointer is kept in a full-screen window that is the active one, while the player keeps
    /// it there, and nowhere else.
    #[test]
    fn only_a_focused_full_screen_window_keeps_the_pointer() {
        assert!(FULL.wants_fence());
        for now in [
            Now {
                chosen: false,
                ..FULL
            },
            Now {
                full_screen: false,
                ..FULL
            },
            Now {
                focused: false,
                ..FULL
            },
            Now { held: true, ..FULL },
            Now {
                popped_out: true,
                ..FULL
            },
        ] {
            assert!(!now.wants_fence(), "{now:?}");
        }
    }

    /// Put once, kept while nothing changes, put again around a new area, and lifted when the
    /// window stops wanting it. Windows puts it every time.
    #[test]
    fn a_fence_is_put_kept_moved_and_lifted() {
        let at = Instant::now();
        assert_eq!(
            fence_step(Fence::Off, FULL, AREA, false, at),
            FenceStep::Put
        );
        assert_eq!(
            fence_step(Fence::On(AREA), FULL, AREA, false, at),
            FenceStep::Keep
        );
        assert_eq!(
            fence_step(Fence::On(AREA), FULL, AREA, true, at),
            FenceStep::Put
        );
        let moved = (Some((2560, 0)), (1920, 1080));
        assert_eq!(
            fence_step(Fence::On(AREA), FULL, moved, false, at),
            FenceStep::Put
        );
        let away = Now {
            focused: false,
            ..FULL
        };
        assert_eq!(
            fence_step(Fence::On(AREA), away, AREA, false, at),
            FenceStep::Lift
        );
        assert_eq!(
            fence_step(Fence::Off, away, AREA, false, at),
            FenceStep::Keep
        );
    }

    /// A refusal is asked again a second later, and forgotten once there is nothing to keep.
    #[test]
    fn a_refused_fence_is_asked_again_later() {
        let when = Instant::now();
        let refused = Fence::Refused(when);
        assert_eq!(
            fence_step(refused, FULL, AREA, false, when),
            FenceStep::Keep
        );
        assert_eq!(
            fence_step(refused, FULL, AREA, false, when + RETRY),
            FenceStep::Put
        );
        let windowed = Now {
            full_screen: false,
            ..FULL
        };
        assert_eq!(
            fence_step(refused, windowed, AREA, false, when),
            FenceStep::Forget
        );
    }

    /// A pointer past an edge goes back to the nearest point inside, and one inside stays.
    #[test]
    fn a_pointer_past_the_edge_is_put_back_at_it() {
        let size = (2560, 1440);
        assert_eq!(back_inside((100.0, 200.0), size), None);
        assert_eq!(back_inside((2559.0, 1439.0), size), None);
        assert_eq!(back_inside((2600.0, 200.0), size), Some((2559.0, 200.0)));
        assert_eq!(back_inside((-30.0, 1500.0), size), Some((0.0, 1439.0)));
    }
}
