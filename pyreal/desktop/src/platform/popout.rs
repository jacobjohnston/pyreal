//! Popped-out windows: further windows on the desktop beside the game's, each showing one panel of
//! the interface. They are made and closed as the client asks ([`WindowHost::set_popouts`]), and
//! what the player does in them is queued by popped-out window, apart from the game window's
//! events: one of theirs, a close above all, is never read as the game's.
//!
//! They have no frame or title bar of the system's: the interface draws its own in them, and asks
//! for the system's move when the player takes hold of it (`PopoutRequest::moving`); on a Mac the
//! window follows the pointer itself until the button is let go (`MOVES_ITSELF`). On Windows
//! the game's window owns them (`owned_by`): they have no buttons of their own on the taskbar,
//! stand in front of it, and are put away with it.
//!
//! A window is made while the event loop runs, which is the only time one can be; it is made
//! hidden and shown on a later drain, once there has been a frame to draw on it.
//!
//! [`WindowHost::set_popouts`]: pyreal_client_runtime::platform::window::WindowHost::set_popouts

use std::collections::BTreeSet;
use std::sync::Arc;

use pyreal_client_contract::window::{PopoutEvent, PopoutRequest, PopoutWindow};
use pyreal_input::host::HostEvent;
use pyreal_input::keys::MouseButton;
use winit::dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes, WindowButtons};

use super::window::{kept_from_physical, kept_to_position, monitor_area};

/// Whether this build offers popped-out windows: on Windows and macOS. The one place another
/// system is added once its windows have been tried (`docs/UNDOCKED_WINDOWS.md`).
pub(super) const OFFERED: bool = cfg!(any(windows, target_os = "macos"));

/// Whether the game's window owns the popped-out ones: on Windows.
const OWNED: bool = cfg!(windows);

/// Whether a window taken by its title bar follows the pointer itself, rather than by the system's
/// move: on a Mac, whose move starts from the event being handled, and the request comes a frame
/// after the press.
const MOVES_ITSELF: bool = cfg!(target_os = "macos");

/// Where the pointer is on the desktop, in points from the main screen's top left.
#[cfg(target_os = "macos")]
fn pointer_on_desktop() -> Option<(f64, f64)> {
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let at = CGEvent::new(source).ok()?.location();
    Some((at.x, at.y))
}

#[cfg(not(target_os = "macos"))]
fn pointer_on_desktop() -> Option<(f64, f64)> {
    None
}

/// Where a window moved from `window` by the pointer going from `from` to `to` stands.
fn moved_to(window: (f64, f64), from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    (window.0 + to.0 - from.0, window.1 + to.1 - from.1)
}

/// The title bar buttons of a popped-out window: one the game's window owns has nowhere on the
/// taskbar to be brought back from, so it cannot be minimized by itself.
fn buttons(owned: bool) -> WindowButtons {
    if owned {
        WindowButtons::CLOSE
    } else {
        WindowButtons::CLOSE | WindowButtons::MINIMIZE
    }
}

/// `attributes` for a window `owner` owns: the system then gives it no button on the taskbar and no
/// place of its own in Alt+Tab, keeps it in front of its owner, and hides it while its owner is
/// minimized. Its corners stay square, as the frame drawn in it has them.
#[cfg(windows)]
fn owned_by(attributes: WindowAttributes, owner: &Window) -> WindowAttributes {
    use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let attributes = attributes.with_corner_preference(CornerPreference::DoNotRound);
    match owner.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => attributes.with_owner_window(h.hwnd.get()),
        _ => attributes,
    }
}

#[cfg(not(windows))]
fn owned_by(attributes: WindowAttributes, _owner: &Window) -> WindowAttributes {
    attributes
}

/// Whether a popped-out window has nothing to be drawn on: minimized itself, or, `owned`, hidden
/// with the game's window, each as the system says it is minimized.
fn put_away(own: Option<bool>, owner: Option<bool>, owned: bool) -> bool {
    own == Some(true) || (owned && owner == Some(true))
}

/// Places are kept in points on a Mac, whose screens of different scales share one desktop only
/// in points; in pixels elsewhere ([`kept_from_physical`]).
const PLACES_IN_POINTS: bool = cfg!(target_os = "macos");

/// How far down and right of the game window's corner a window with no place opens, in the units
/// places are kept in, and how much further each next one open does.
const OFFSET: i32 = 80;
const STEP: i32 = 40;

/// The point of a window's title bar that must be on a screen for it to be put back where it
/// was: this far right of and below its corner.
const GRIP: (i32, i32) = (60, 12);

/// A screen's corner and size.
type Screen = ((i32, i32), (u32, u32));

/// Whether a window put at `at` would have its title bar on one of `screens`, in the same units.
fn on_a_screen(at: (i32, i32), screens: &[Screen]) -> bool {
    let (x, y) = (i64::from(at.0 + GRIP.0), i64::from(at.1 + GRIP.1));
    screens.iter().any(|((left, top), (w, h))| {
        let (left, top) = (i64::from(*left), i64::from(*top));
        x >= left && y >= top && x < left + i64::from(*w) && y < top + i64::from(*h)
    })
}

/// The screens `window` can see, in the units places are kept in.
fn screens(window: &Window) -> Vec<Screen> {
    window
        .available_monitors()
        .filter_map(|m| {
            let (at, size) = monitor_area(&m)?;
            let corner = kept_from_physical((at.x, at.y), m.scale_factor(), PLACES_IN_POINTS);
            let far = kept_from_physical(
                (
                    at.x.saturating_add_unsigned(size.width),
                    at.y.saturating_add_unsigned(size.height),
                ),
                m.scale_factor(),
                PLACES_IN_POINTS,
            );
            Some((corner, (far.0.abs_diff(corner.0), far.1.abs_diff(corner.1))))
        })
        .collect()
}

/// The window pixels one of the game window's units takes on a popped-out window: that window's
/// monitor's scale over the game window's, times the game window's own pixels to its unit.
fn pixels_per_unit(scale: f64, main_scale: f64, main_pixels_per_unit: f64) -> f64 {
    if main_scale > 0.0 {
        scale / main_scale * main_pixels_per_unit
    } else {
        main_pixels_per_unit
    }
}

/// The size in window pixels of a window asked for `size` in the game window's units.
fn pixel_size(size: (u32, u32), per_unit: f64) -> (u32, u32) {
    let pixels = |v: u32| {
        let px = (f64::from(v) * per_unit).round().clamp(1.0, 16_384.0);
        // In range by the clamp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let px = px as u32;
        px
    };
    (pixels(size.0), pixels(size.1))
}

/// What a popped-out window's host event says to its panel, if anything. Keys are not among them:
/// they go the game window's way ([`Popouts::event`]).
fn popout_event(event: &HostEvent) -> Option<PopoutEvent> {
    Some(match *event {
        HostEvent::CloseRequested => PopoutEvent::CloseRequested,
        HostEvent::CursorMoved { x, y } => PopoutEvent::PointerMoved { x, y },
        HostEvent::CursorLeft => PopoutEvent::PointerLeft,
        HostEvent::MouseInput { button, pressed } => PopoutEvent::Button {
            button: match button {
                MouseButton::Left => 0,
                MouseButton::Right => 1,
                MouseButton::Middle => 2,
                _ => return None,
            },
            pressed,
        },
        HostEvent::MouseWheel { notches } => PopoutEvent::Wheel { notches },
        HostEvent::Focused(true) => PopoutEvent::Focused,
        HostEvent::Focused(false) => PopoutEvent::Unfocused,
        _ => return None,
    })
}

/// `event` onto `queue`, a pointer's move replacing the same window's move right before it.
fn queue_event(queue: &mut Vec<(u32, PopoutEvent)>, id: u32, event: PopoutEvent) {
    if let (
        PopoutEvent::PointerMoved { .. },
        Some((last, held @ PopoutEvent::PointerMoved { .. })),
    ) = (event, queue.last_mut())
    {
        if *last == id {
            *held = event;
            return;
        }
    }
    queue.push((id, event));
}

/// Where `window` stands, in the units places are kept in.
fn kept_place(window: &Window) -> Option<(i32, i32)> {
    let at = window.outer_position().ok()?;
    Some(kept_from_physical(
        (at.x, at.y),
        window.scale_factor(),
        PLACES_IN_POINTS,
    ))
}

/// The top-left corner of `window`'s client area on the desktop, in pixels.
pub(super) fn client_origin(window: &Window) -> Option<(i32, i32)> {
    let at = window.inner_position().ok()?;
    Some((at.x, at.y))
}

/// A window made.
#[derive(Debug)]
struct Open {
    id: u32,
    /// Shared with its drawing surface.
    window: Arc<Window>,
    title: String,
    /// The size last asked of the window system, in window pixels.
    asked: (u32, u32),
    shown: bool,
    /// While it follows the pointer ([`MOVES_ITSELF`]): where it and the pointer stood when taken,
    /// in points.
    moving: Option<((f64, f64), (f64, f64))>,
}

impl Open {
    /// Follow the pointer from now until the button is let go.
    fn start_moving(&mut self) {
        if self.moving.is_some() {
            return;
        }
        let (Ok(at), Some(pointer)) = (self.window.outer_position(), pointer_on_desktop()) else {
            return;
        };
        let at = at.to_logical::<f64>(self.window.scale_factor());
        self.moving = Some(((at.x, at.y), pointer));
    }

    /// Move by `shift` of its own pixels, while it follows the pointer too.
    fn shift(&mut self, shift: (i32, i32)) {
        if shift == (0, 0) {
            return;
        }
        let scale = self.window.scale_factor();
        if let Some((at, _)) = &mut self.moving {
            at.0 += f64::from(shift.0) / scale;
            at.1 += f64::from(shift.1) / scale;
            return;
        }
        if let Ok(at) = self.window.outer_position() {
            let to = PhysicalPosition::new(at.x + shift.0, at.y + shift.1);
            self.window.set_outer_position(to);
        }
    }

    /// Stand where the pointer has taken it.
    fn follow(&self) {
        let (Some((window, from)), Some(to)) = (self.moving, pointer_on_desktop()) else {
            return;
        };
        let (x, y) = moved_to(window, from, to);
        self.window.set_outer_position(LogicalPosition::new(x, y));
    }
}

/// The popped-out windows.
#[derive(Debug, Default)]
pub(super) struct Popouts {
    /// What the client last asked for.
    wanted: Vec<PopoutRequest>,
    open: Vec<Open>,
    /// Asked for and refused by the window system: not tried again until no longer asked for.
    failed: BTreeSet<u32>,
    events: Vec<(u32, PopoutEvent)>,
    /// Whether there has been a popped-out window this run.
    used: bool,
}

impl Popouts {
    /// Whether a window asked for is still to be made.
    pub(super) fn to_make(&self) -> bool {
        self.wanted
            .iter()
            .any(|w| !self.failed.contains(&w.id) && self.open.iter().all(|o| o.id != w.id))
    }

    /// The windows there are to be from now on. One no longer asked for is closed now (its
    /// surface is gone already); one asked for anew is made by the next drain ([`Self::make`]).
    pub(super) fn want(&mut self, wanted: &[PopoutRequest], main: &Window, per_unit: f64) {
        self.wanted = wanted.to_vec();
        let asked = |id: u32| wanted.iter().any(|w| w.id == id);
        self.failed.retain(|id| asked(*id));
        self.events.retain(|(id, _)| asked(*id));
        // Hidden first: the window itself goes once its surface has let go of it too.
        for o in self.open.iter().filter(|o| !asked(o.id)) {
            o.window.set_visible(false);
        }
        self.open.retain(|o| asked(o.id));
        for o in &mut self.open {
            let Some(want) = wanted.iter().find(|w| w.id == o.id) else {
                continue;
            };
            if o.title != want.title {
                o.window.set_title(&want.title);
                o.title.clone_from(&want.title);
            }
            if want.moving && MOVES_ITSELF {
                o.start_moving();
            } else if want.moving {
                if let Err(e) = o.window.drag_window() {
                    tracing::warn!("popped-out window {} would not move: {e}", o.id);
                }
            }
            o.shift(want.shift);
            o.follow();
            let scale = o.window.scale_factor();
            let size = pixel_size(
                want.size,
                pixels_per_unit(scale, main.scale_factor(), per_unit),
            );
            if o.asked != size {
                o.asked = size;
                let _ = o
                    .window
                    .request_inner_size(PhysicalSize::new(size.0, size.1));
            }
        }
    }

    /// Make each window asked for and not yet there, answering those made. One the window system
    /// refuses is answered as such ([`PopoutEvent::Refused`]), which docks its panel.
    pub(super) fn make(
        &mut self,
        event_loop: &ActiveEventLoop,
        main: &Window,
        per_unit: f64,
    ) -> Vec<&Window> {
        let before = self.open.len();
        for want in &self.wanted {
            if self.failed.contains(&want.id) || self.open.iter().any(|o| o.id == want.id) {
                continue;
            }
            // At the game window's monitor's scale until the window says its own.
            let size = pixel_size(want.size, per_unit);
            let mut attributes = Window::default_attributes()
                .with_title(want.title.clone())
                .with_inner_size(PhysicalSize::new(size.0, size.1))
                .with_resizable(false)
                .with_decorations(false)
                .with_enabled_buttons(buttons(OWNED))
                .with_visible(false);
            attributes = owned_by(attributes, main);
            // Where it was left, if a screen is still there; else by the game window's corner.
            let screens = screens(main);
            let place = want.at.filter(|at| on_a_screen(*at, &screens)).or_else(|| {
                let at = kept_place(main)?;
                let offset = OFFSET + STEP * i32::try_from(self.open.len() % 8).unwrap_or(0);
                Some((at.0 + offset, at.1 + offset))
            });
            if let Some(place) = place {
                attributes = attributes.with_position(kept_to_position(place, PLACES_IN_POINTS));
            }
            match event_loop.create_window(attributes) {
                Ok(window) => {
                    let own = pixel_size(
                        want.size,
                        pixels_per_unit(window.scale_factor(), main.scale_factor(), per_unit),
                    );
                    // A Mac reads the size asked for at its main screen's scale, which need not
                    // be the window's.
                    let have = window.inner_size();
                    if own != (have.width, have.height) {
                        let _ = window.request_inner_size(PhysicalSize::new(own.0, own.1));
                    }
                    tracing::info!("popped-out window {}: {:?}, {own:?}", want.id, want.title);
                    self.used = true;
                    self.open.push(Open {
                        id: want.id,
                        window: Arc::new(window),
                        title: want.title.clone(),
                        asked: own,
                        shown: false,
                        moving: None,
                    });
                }
                Err(e) => {
                    tracing::warn!("popped-out window {} could not be made: {e}", want.id);
                    self.failed.insert(want.id);
                    self.events.push((want.id, PopoutEvent::Refused));
                }
            }
        }
        self.open[before..].iter().map(|o| &*o.window).collect()
    }

    /// Show the windows made before the drain about to run: the client has had a frame to draw on
    /// them.
    pub(super) fn show_made(&mut self) {
        for o in self.open.iter_mut().filter(|o| !o.shown) {
            o.window.set_visible(true);
            o.shown = true;
        }
    }

    /// The windows there are, as the client draws on them.
    pub(super) fn list(&self, main: &Window, per_unit: f64) -> Vec<PopoutWindow> {
        self.open
            .iter()
            .filter_map(|o| {
                let handles = super::window::window_handles(&o.window)
                    .map_err(|e| tracing::warn!("popped-out window {}: {e}", o.id))
                    .ok()?;
                // A window put away has nothing to draw; the system may go on saying its size.
                let away = put_away(o.window.is_minimized(), main.is_minimized(), OWNED);
                let size = if away {
                    PhysicalSize::new(0, 0)
                } else {
                    o.window.inner_size()
                };
                Some(PopoutWindow {
                    id: o.id,
                    handles,
                    target: o.window.clone(),
                    size: (size.width, size.height),
                    pixels_per_unit: pixels_per_unit(
                        o.window.scale_factor(),
                        main.scale_factor(),
                        per_unit,
                    ),
                    shown: o.shown,
                    at: kept_place(&o.window).filter(|_| !away),
                    origin: client_origin(&o.window).filter(|_| !away),
                    screen: o.window.current_monitor().and_then(|m| {
                        let (at, size) = monitor_area(&m)?;
                        Some((at.x, at.x.saturating_add_unsigned(size.width)))
                    }),
                    in_front: OWNED,
                })
            })
            .collect()
    }

    /// An event of a window that is not the game's: queued for its panel if it is one of these.
    /// `true` for a key or the modifiers typed in one, which go on as the game window's do: the
    /// interface says which window a key is for.
    pub(super) fn event(&mut self, window: winit::window::WindowId, event: &WindowEvent) -> bool {
        let Some(open) = self.open.iter_mut().find(|o| o.window.id() == window) else {
            return false;
        };
        let id = open.id;
        match event {
            WindowEvent::CursorMoved { .. } => open.follow(),
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Released,
                button: winit::event::MouseButton::Left,
                ..
            }
            | WindowEvent::Focused(false) => open.moving = None,
            _ => {}
        }
        if matches!(
            event,
            WindowEvent::KeyboardInput { .. } | WindowEvent::ModifiersChanged(_)
        ) {
            return true;
        }
        if let Some(event) = super::window::host_event(event)
            .as_ref()
            .and_then(popout_event)
        {
            queue_event(&mut self.events, id, event);
        }
        false
    }

    /// What the player did to the windows since last asked.
    pub(super) fn take_events(&mut self) -> Vec<(u32, PopoutEvent)> {
        std::mem::take(&mut self.events)
    }

    /// The events waiting to be taken.
    pub(super) fn waiting(&self) -> &[(u32, PopoutEvent)] {
        &self.events
    }

    /// Whether one of the windows is the active one.
    pub(super) fn focused(&self) -> bool {
        self.open.iter().any(|o| o.window.has_focus())
    }

    /// Whether a popped-out window is open.
    pub(super) fn any_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether there has been a popped-out window this run.
    pub(super) const fn used(&self) -> bool {
        self.used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_taken_by_its_title_bar_goes_as_far_as_the_pointer() {
        assert_eq!(
            moved_to((673.0, 173.0), (900.0, 190.0), (1000.0, 150.0)),
            (773.0, 133.0)
        );
        assert_eq!(moved_to((10.0, 20.0), (5.0, 5.0), (5.0, 5.0)), (10.0, 20.0));
    }

    #[test]
    fn a_window_on_a_denser_monitor_is_as_large_to_the_eye() {
        // The same monitor: the game window's own units.
        assert!((pixels_per_unit(1.0, 1.0, 1.0) - 1.0).abs() < 1e-9);
        // A 200% monitor beside a 100% game window, and the other way about.
        assert_eq!(
            pixel_size((400, 300), pixels_per_unit(2.0, 1.0, 1.0)),
            (800, 600)
        );
        assert_eq!(
            pixel_size((400, 300), pixels_per_unit(1.0, 1.5, 1.0)),
            (267, 200)
        );
        // A game window whose unit is two of its pixels, beside one of the same scale.
        assert_eq!(
            pixel_size((400, 300), pixels_per_unit(2.0, 2.0, 2.0)),
            (800, 600)
        );
        assert_eq!(pixel_size((0, 0), 1.0), (1, 1), "never nothing");
    }

    #[test]
    fn only_the_pointer_the_buttons_the_wheel_and_a_close_reach_a_popped_out_panel() {
        assert_eq!(
            popout_event(&HostEvent::CloseRequested),
            Some(PopoutEvent::CloseRequested)
        );
        assert_eq!(
            popout_event(&HostEvent::MouseInput {
                button: MouseButton::Right,
                pressed: true
            }),
            Some(PopoutEvent::Button {
                button: 1,
                pressed: true
            })
        );
        assert_eq!(
            popout_event(&HostEvent::Focused(false)),
            Some(PopoutEvent::Unfocused)
        );
        assert_eq!(
            popout_event(&HostEvent::Focused(true)),
            Some(PopoutEvent::Focused)
        );
        assert_eq!(popout_event(&HostEvent::Destroyed), None);
        assert_eq!(
            popout_event(&HostEvent::Resized {
                width: 1,
                height: 1
            }),
            None
        );
    }

    #[test]
    fn a_window_goes_back_where_it_was_only_while_a_screen_is_there() {
        // Two screens: one at the origin, one to its left.
        let screens = [((0, 0), (1920, 1080)), ((-2560, 0), (2560, 1440))];
        assert!(on_a_screen((100, 100), &screens));
        assert!(on_a_screen((-2500, 1300), &screens), "on the left one");
        assert!(on_a_screen((-50, 0), &screens), "across the two");
        assert!(!on_a_screen((3000, 100), &screens), "a screen taken away");
        assert!(!on_a_screen((100, -200), &screens), "above them all");
        assert!(!on_a_screen((100, 100), &[]), "no screens known");
    }

    #[test]
    fn a_window_the_game_window_owns_is_put_away_with_it_and_not_by_itself() {
        assert!(
            put_away(Some(false), Some(true), true),
            "the game's minimized"
        );
        assert!(!put_away(Some(false), Some(true), false), "on its own");
        assert!(put_away(Some(true), Some(false), false));
        assert!(!put_away(Some(false), Some(false), true));
        assert!(!put_away(None, None, true), "a system that does not say");
        assert!(!buttons(true).contains(WindowButtons::MINIMIZE));
        assert!(buttons(false).contains(WindowButtons::MINIMIZE));
        assert!(buttons(true).contains(WindowButtons::CLOSE));
    }

    #[test]
    fn a_run_of_pointer_moves_is_one_and_a_press_keeps_its_place() {
        let at = |x| PopoutEvent::PointerMoved { x, y: 0.0 };
        let press = PopoutEvent::Button {
            button: 0,
            pressed: true,
        };
        let mut queue = Vec::new();
        for (id, e) in [
            (0, at(1.0)),
            (0, at(2.0)),
            (1, at(3.0)),
            (1, press),
            (1, at(4.0)),
        ] {
            queue_event(&mut queue, id, e);
        }
        assert_eq!(
            queue,
            [(0, at(2.0)), (1, at(3.0)), (1, press), (1, at(4.0))]
        );
    }
}
