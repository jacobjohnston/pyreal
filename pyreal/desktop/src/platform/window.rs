//! The window, the display it sits on, and the event pump.
//!
//! `winit` is named here and in [`crate::pump`] and nowhere else in the client's logic modules:
//! window creation, monitor enumeration, the event loop's handlers, presentation-time window
//! placement, the application icon on each of the three platforms, the dat cursors as the window
//! system's own, and the fly-cam's raw key arms all live here, so the application state machine can
//! be compiled, read and driven without a window system. `WindowHost` is what `App` actually needs from a window; the two
//! implementations are the real one (`WinitWindow`) and the headless one (`NullWindow`).
//!
//! The events the pump hands back are `HostEvent`s: plain data, no windowing type in any field.
//! `crate::pump` maps them onto the Win32-style `MSG`s consumed by the input pipeline, which is
//! the adapter — *"`winit` events in, Win32 messages out"* — one layer down.
//!
//! `PumpedEvents`, `WindowHost`, `NullWindow` and `headless_screen_metrics` are
//! [`pyreal_client_runtime::platform::window`]'s, re-exported here. The runtime's host event is the
//! window's lifecycle alone; `pyreal_input::host::HostEvent` adds the devices. What is here is
//! `winit`: the real window, monitor enumeration, icon and event mapping.
//!
//! **The icon is a different object on each platform**, which is why it has an arm per platform
//! and not one: Windows reads it out of the executable's resource section (`build.rs` links it
//! there and the window loads that same resource), X11 carries it on the window as pixels, and
//! macOS reads it out of the application bundle, so this module has nothing to set there. The
//! three start from one picture, kept in `assets/` in the three forms those platforms read.
//!
//! **The window is made inside its event loop.** The loop is started first, and the window is
//! made when the loop reports itself running, which every desktop backend does on its first
//! drain; [`open_window`](crate::platform::window::open_window) drains until it has. The window and the loop are then shared with the
//! cursor images ([`DesktopWindow`](crate::platform::window::DesktopWindow)), which make cursors on the loop between drains.
//!
//! **The window keeps its events.** `WinitWindow` hands the runtime no events from its drain;
//! it queues every one, lifecycle and device alike and in arrival order, on the `WindowEvents`
//! it shares with the front end, which routes them when the runtime asks it to
//! (`Shell::window_input`). One queue keeps the order: a key pressed before a focus loss is
//! released by that loss, and an Alt held before a close request swallows it.

/// The runtime's window seam, the shared event, its lifecycle half and the window's event queue:
/// the client shell's, which every platform shares.
pub use {
    pyreal_client_runtime::platform::window::headless_screen_metrics,
    pyreal_client_runtime::platform::window::NullWindow,
    pyreal_client_runtime::platform::window::PumpedEvents,
    pyreal_client_runtime::platform::window::WindowHost,
    pyreal_client_runtime::platform::window::STANDARD_DISPLAY_MODES,
    pyreal_client_shell::platform::window::lifecycle,
    pyreal_client_shell::platform::window::WindowEvents, pyreal_input::host::HostEvent,
};

use pyreal_client_contract::options::store::DisplayMode;
use pyreal_client_contract::window::{PopoutEvent, PopoutRequest, PopoutWindow};
use pyreal_client_contract::window_proc::{Rect, ScreenMetrics};

use super::popout::Popouts;
use pyreal_client_shell::pointer::PutBack;
use {pyreal_input::keys::Key, pyreal_input::keys::MouseButton};

/// `GetSystemMetrics(SM_CXSCREEN / SM_CYSCREEN)` plus the monitor's own
/// origin and usable rectangle, out of `winit`: this crate is `#![forbid(unsafe_code)]`.
///
/// The original client reads the primary work area with `SystemParametersInfoA(SPI_GETWORKAREA)`.
/// This rebuild deliberately supports non-primary monitor coordinates, so it queries the selected
/// monitor with `GetMonitorInfoW` instead. Query failure takes the same no-clamp arm.
///
/// Falls back to the requested extent when there is no monitor at all (a headless run, or a
/// session with the display asleep), which keeps the arithmetic defined.
fn monitor_metrics(
    monitor: Option<&winit::monitor::MonitorHandle>,
    frame_metrics: (i32, i32, i32),
) -> pyreal_client_contract::window_proc::ScreenMetrics {
    let seen = monitor.and_then(|m| Some((m, monitor_area(m)?)));
    let (size, pos, work_area) = seen.map_or(((800u32, 600u32), (0, 0), None), |(m, (p, s))| {
        // The work area is a Win32 notion (`SPI_GETWORKAREA`); winit exposes no equivalent on
        // X11, Wayland or macOS, so those take retail's no-work-area branch.
        #[cfg(windows)]
        let work_area = {
            use winit::platform::windows::MonitorHandleExtWindows as _;
            monitor_work_area(m.hmonitor())
        };
        #[cfg(not(windows))]
        let (_, work_area) = (m, None);
        ((s.width, s.height), (p.x, p.y), work_area)
    });
    pyreal_client_contract::window_proc::ScreenMetrics {
        cx_screen: i32::try_from(size.0).unwrap_or(i32::MAX),
        cy_screen: i32::try_from(size.1).unwrap_or(i32::MAX),
        cx_dlg_frame: frame_metrics.0,
        cy_caption: frame_metrics.1,
        cy_dlg_frame: frame_metrics.2,
        work_area,
        origin: pos,
    }
}

/// `IDI_APP`, the icon ordinal `pyreal.rc` gives the application icon. Keep the two in step:
/// nothing checks at build time that the resource exists, and a missing one is a silent fall back
/// to the generic executable icon -- which is exactly what a window with no icon at all looks like.
#[cfg(windows)]
const IDI_APP: u16 = 1;

/// Put the executable's own icon on the window.
///
/// `build.rs` links `assets/pyreal.ico` into the binary, which is enough for Explorer, the taskbar
/// and Alt-Tab -- they read the icon out of the *file* before the process starts. A **window** is
/// a different thing: its icon comes from `WM_SETICON` or from the class winit registered, and
/// winit registers its class with none, so a window nobody sets an icon on gets the system
/// default. That is why the icon was visible on the exe and absent from the title bar.
///
/// Two sizes, because Windows asks for two and scales badly when it has to invent one: `ICON_SMALL`
/// (the title bar and the Alt-Tab row) and `ICON_BIG` (the taskbar button), at 16x16 and 32x32
/// times the display's scale ([`icon_sizes`]). The window is made at the scale it is not yet
/// known to have, so the attributes carry the 100% pair and [`set_application_icon`] sets the
/// pair again for the window's real scale, once it exists and whenever that scale changes.
/// `assets/pyreal.ico` carries a real frame for each common scale, so `LoadImage` picks rather
/// than resamples.
///
/// A failure here is not a startup failure. `Icon::from_resource` can only fail when the resource
/// is missing, and a client that runs with the wrong icon is worth more than one that refuses to
/// start over a picture; the reason is printed instead, because a silent generic icon is precisely
/// the symptom that sent this round-trip.
#[cfg(windows)]
fn with_application_icon(
    builder: winit::window::WindowAttributes,
    _look: &WindowLook,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::{IconExtWindows as _, WindowAttributesExtWindows as _};

    let load = |w: u32, h: u32| {
        winit::window::Icon::from_resource(IDI_APP, Some(winit::dpi::PhysicalSize::new(w, h)))
            .map_err(|e| tracing::warn!("icon resource {IDI_APP} at {w}x{h}: {e}"))
            .ok()
    };
    builder
        .with_window_icon(load(16, 16))
        .with_taskbar_icon(load(32, 32))
}

/// The title bar's and the taskbar's icon sizes, in pixels, at a display scale: 16 and 32 times
/// the scale, rounded, as Windows sizes `SM_CXSMICON` and `SM_CXICON` per monitor.
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_sizes(scale_factor: f64) -> (u32, u32) {
    // Icons are never drawn below 100%, nor above 8x (a 256-pixel taskbar frame).
    let scale = if scale_factor.is_finite() {
        scale_factor.clamp(1.0, 8.0)
    } else {
        1.0
    };
    let at = |base: u32| {
        let px = (f64::from(base) * scale).round();
        // In range by the clamp: at most 256.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let px = px as u32;
        px
    };
    (at(16), at(32))
}

/// The application icon again, at the window's current scale. See [`with_application_icon`].
#[cfg(windows)]
fn set_application_icon(window: &winit::window::Window) {
    use winit::platform::windows::{IconExtWindows as _, WindowExtWindows as _};

    let (small, big) = icon_sizes(window.scale_factor());
    let load = |px: u32| {
        winit::window::Icon::from_resource(IDI_APP, Some(winit::dpi::PhysicalSize::new(px, px)))
            .map_err(|e| tracing::warn!("icon resource {IDI_APP} at {px}x{px}: {e}"))
            .ok()
    };
    window.set_window_icon(load(small));
    window.set_taskbar_icon(load(big));
}

#[cfg(not(windows))]
fn set_application_icon(_window: &winit::window::Window) {}

/// The window's icon, as pixels, for the window systems that want it that way.
///
/// X11 carries the icon on the window itself (`_NET_WM_ICON`, which is exactly this: width,
/// height and straight RGBA), so a client that sets it is a client whose task bar, window list
/// and Alt-Tab are right whether or not the session has a `.desktop` file installed for it.
/// Wayland is the exception -- a Wayland surface has no icon property, and the compositor takes
/// the picture from the `.desktop` entry the application was launched from -- so winit answers
/// that request by ignoring it, and nothing here is wasted but the decode.
/// The product's icon pixels ([`WindowLook::icon_png`]) decoded, or `None` with the reason logged.
///
/// **One size, and a large one.** `_NET_WM_ICON` is a *list* of images and the window manager
/// picks the one nearest the size it is about to draw -- but `winit`'s window attribute holds a
/// single `Icon` and its X11 backend writes a single entry, so the choice is not how many but
/// which. It is 256 because the consumers differ by an order of magnitude: a task-bar button is
/// 22 to 48 pixels and a desktop's window switcher or overview draws 128 or 256. Going down from
/// 256 is a resample every toolkit does well; coming up from 64 is blur that cannot be undone.
/// The cost of the larger one is an image sent once, when the window is created.
#[cfg(not(any(windows, target_os = "macos")))]
fn window_icon(icon_png: &[u8]) -> Option<winit::window::Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(icon_png))
        .read_info()
        .map_err(|e| tracing::warn!("window icon: {e}"))
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut pixels)
        .map_err(|e| tracing::warn!("window icon: {e}"))
        .ok()?;
    // The asset is 8-bit RGBA and `Icon::from_rgba` takes nothing else. Checked rather than
    // assumed, because the check costs one comparison and the alternative is a window wearing
    // whatever a misread buffer happens to look like.
    if (frame.color_type, frame.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        tracing::warn!(
            "window icon: expected 8-bit RGBA, got {:?} {:?}",
            frame.color_type,
            frame.bit_depth
        );
        return None;
    }
    pixels.truncate(frame.buffer_size());
    winit::window::Icon::from_rgba(pixels, frame.width, frame.height)
        .map_err(|e| tracing::warn!("window icon: {e}"))
        .ok()
}

/// Put the icon on the window: X11 and the other window systems that take one.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn with_application_icon(
    builder: winit::window::WindowAttributes,
    look: &WindowLook,
) -> winit::window::WindowAttributes {
    builder.with_window_icon(window_icon(look.icon_png))
}

/// On Linux the icon is also found by name: the window carries the product's application id (its
/// Wayland app id and its X11 class), and the desktop takes the icon from the `.desktop` entry of
/// that name. A Wayland window has no other way to show one; the product writes the entry before
/// the window opens (`Product::before_window`).
#[cfg(target_os = "linux")]
fn with_application_icon(
    builder: winit::window::WindowAttributes,
    look: &WindowLook,
) -> winit::window::WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland as _;

    builder
        .with_window_icon(window_icon(look.icon_png))
        .with_name(look.app_id, look.app_id)
}

/// macOS puts no icon on a window at all -- a Cocoa window shows one only for a document, and
/// that one is the document's -- so there is nothing to add to the builder here, and nothing this
/// process can usefully do at run time either.
///
/// **An application is a bundle on this platform**, and its icon is read out of that bundle by
/// Finder, the Dock and the switcher before the process starts, exactly as Windows reads one out
/// of the executable. `cargo xtask bundle-macos` builds it, from `assets/Pyreal.icon`. A binary
/// run straight out of `target/` is not an application in that sense and wears the generic
/// executable icon, which is the platform's answer and not a gap in this module.
#[cfg(target_os = "macos")]
fn with_application_icon(
    builder: winit::window::WindowAttributes,
    _look: &WindowLook,
) -> winit::window::WindowAttributes {
    builder
}

/// The adapter mode list used to build the resolution and refresh-rate drop-downs.
///
/// Retail fills it in, from D3D9's
/// `IDirect3D9::EnumAdapterModes`. This build has no D3D9 and this crate is
/// `#![forbid(unsafe_code)]`, so the same enumeration arrives through `winit`'s
/// `MonitorHandle::video_modes`, which on Windows is `EnumDisplaySettingsExW` over the monitor's
/// device — the same driver list D3D9 reports, one layer down.
///
/// Two conversions, both stated:
///
/// * **`refresh_rate_millihertz` to whole Hz**, rounded to nearest. The client's display-mode
///   record holds the refresh rate as an integer, and a driver that reports 59 940 mHz means 60.
/// * **`bit_depth` as the format's bits-per-pixel value.** The compatibility gate uses the *depth*
///   of the mode's pixel format and no other property of the format, so the depth is what this
///   carries. A monitor reporting a depth of 0 (which some backends do) is filtered out by the
///   same `< 32` comparison the client uses, which is why the fall-back below exists.
fn adapter_display_modes(
    monitor: Option<&winit::monitor::MonitorHandle>,
) -> Vec<pyreal_client_contract::options::store::DisplayMode> {
    use pyreal_client_contract::options::store::DisplayMode;

    let Some(m) = monitor else { return Vec::new() };
    m.video_modes()
        .map(|v| {
            let s = v.size();
            DisplayMode {
                width: s.width,
                height: s.height,
                refresh_rate: v.refresh_rate_millihertz().saturating_add(500) / 1000,
                bits_per_pixel: u32::from(v.bit_depth()),
            }
        })
        .collect()
}

// -------------------------------------------------------------------------------------------
// The real window
// -------------------------------------------------------------------------------------------

/// The window and the event loop it belongs to, shared by the [`WinitWindow`] that pumps the loop
/// and the cursor images that make cursors on it ([`cursor_window`]).
///
/// The window is declared first so it is dropped first, before the loop it was made on.
pub struct DesktopWindow {
    window: winit::window::Window,
    /// The popped-out panels' windows, dropped before the loop they were made on.
    popouts: std::cell::RefCell<Popouts>,
    /// Borrowed mutably only while a drain runs; a cursor is made between drains.
    event_loop: std::cell::RefCell<winit::event_loop::EventLoop<()>>,
    /// How the window holds the pointer for a camera drag, if it does.
    hold: std::cell::Cell<Hold>,
    /// Whether the window keeps the pointer inside it while full screen ([`super::fence`]).
    fence: std::cell::Cell<super::fence::Fence>,
    /// The player's Keep Pointer on Game Screen, as the client last told it.
    keep_pointer_chosen: std::cell::Cell<bool>,
    /// Where the pointer was last reported, in the window's pixels: where a Mac puts it back.
    pointer_at: std::cell::Cell<Option<(f64, f64)>>,
    /// What the client counts the window's size and the pointer in.
    units: ClientUnits,
    /// A datagram woke the loop through [`WindowHost::packet_waker`] since the last wait.
    packet_woke: std::cell::Cell<bool>,
}

/// How the window holds the pointer for a camera drag.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    /// Not held: the pointer moves, and is shown.
    Free,
    /// Locked where it is by the window system, which reports the mouse's own movement: on a
    /// window system where the client cannot place the pointer.
    Locked,
    /// Hidden and put back in the middle of the window, its movement read off the window's own
    /// reports of it.
    PutBack(PutBack),
}

/// What the window makes of one of its events while it may hold the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HeldEvent {
    /// Reported as it came.
    Report,
    /// Not reported: the held pointer's report of being put back, or of leaving the window.
    Swallow,
    /// Not reported, and the mouse's movement reported in its place, in client pixels.
    Motion((f64, f64)),
    /// Reported, and the pointer let go of where it is first: the window lost the focus or was
    /// minimised, and another window may need the pointer.
    LetGo,
}

/// One of the window's events, as the window sees it while it may hold the pointer: only what
/// [`held_event`] tells apart.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Seen {
    /// The pointer moved to this point, in client pixels.
    PointerAt((f64, f64)),
    /// The pointer left the window.
    PointerLeft,
    /// The window lost the focus, or was minimised.
    Away,
    Other,
}

impl Seen {
    fn of(event: &winit::event::WindowEvent) -> Self {
        use winit::event::WindowEvent;
        match event {
            WindowEvent::CursorMoved { position, .. } => Self::PointerAt((position.x, position.y)),
            WindowEvent::CursorLeft { .. } => Self::PointerLeft,
            WindowEvent::Focused(false) => Self::Away,
            WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => Self::Away,
            _ => Self::Other,
        }
    }
}

/// What a window holding the pointer as `hold` makes of an event it has seen.
fn held_event(hold: &mut Hold, seen: Seen) -> HeldEvent {
    if *hold == Hold::Free {
        return HeldEvent::Report;
    }
    match seen {
        Seen::PointerAt(at) => match hold {
            Hold::PutBack(put_back) => put_back
                .moved(at)
                .map_or(HeldEvent::Swallow, HeldEvent::Motion),
            _ => HeldEvent::Swallow,
        },
        Seen::PointerLeft => HeldEvent::Swallow,
        Seen::Away => HeldEvent::LetGo,
        Seen::Other => HeldEvent::Report,
    }
}

/// Whether `window` is an X11 window: the one window system here that places the pointer in its
/// own time rather than at once.
fn is_x11(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    window.window_handle().is_ok_and(|h| {
        matches!(
            h.as_raw(),
            RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
        )
    })
}

impl Drop for DesktopWindow {
    /// A pointer held for a camera drag or kept in the window is let go of before it closes.
    fn drop(&mut self) {
        self.let_pointer_go(None);
        self.lift_fence();
    }
}

impl std::fmt::Debug for DesktopWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopWindow")
            .field("window", &self.window.id())
            .finish_non_exhaustive()
    }
}

/// A dat cursor's picture as the window system takes it, before there is a cursor made from it:
/// what building a cursor needs no window for.
#[derive(Debug)]
pub struct CursorPicture(winit::window::CustomCursorSource);

/// A cursor the window system made from a [`CursorPicture`]; cheap to clone, and freed with its
/// last clone.
#[derive(Debug, Clone)]
pub struct HostCursor(winit::window::CustomCursor);

/// The picture of the cursor `bits` describes, `side` pixels square, with its hotspot.
///
/// The picture is the 32x32 image the icon builder made, drawn `side` pixels square
/// ([`pyreal_codecs::cursor::IconBits::rgba_at`]), so a cursor keeps its placement in the top-left
/// corner and its transparent surround, and every pixel is either shown or transparent. The window
/// system refuses a hotspot outside the image, which a 32x32 cursor's bitmap pair would have
/// accepted; one is held to the image's last row or column instead, the nearest place the window
/// system will take.
///
/// # Errors
/// The window system's reason when it will not take the picture.
pub fn cursor_picture(
    bits: &pyreal_codecs::cursor::IconBits,
    side: u32,
    premultiplied: bool,
) -> Result<CursorPicture, String> {
    let extent = u16::try_from(side).unwrap_or(u16::MAX);
    let mut rgba = bits.rgba_at(u32::from(extent));
    if premultiplied {
        premultiply(&mut rgba);
    }
    winit::window::CustomCursor::from_rgba(
        rgba,
        extent,
        extent,
        picture_hotspot(bits.hot_x, extent.into()),
        picture_hotspot(bits.hot_y, extent.into()),
    )
    .map(CursorPicture)
    .map_err(|e| e.to_string())
}

/// Each pixel's colour times its alpha, as macOS and X11 read a cursor's picture.
fn premultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = u8::try_from((u16::from(*c) * a + 127) / 255).unwrap_or(u8::MAX);
        }
    }
}

/// One coordinate of a cursor's hotspot in its picture `side` pixels square: itself in the 32x32
/// picture, or that picture's last row or column when it is past the edge, drawn at `side`.
fn picture_hotspot(h: u32, side: u32) -> u16 {
    let extent = pyreal_codecs::cursor::CURSOR_EXTENT;
    let h = u64::from(h.min(extent - 1)) * u64::from(side) / u64::from(extent);
    u16::try_from(h.min(u64::from(side.saturating_sub(1)))).unwrap_or(0)
}

/// The side in pixels of the cursor's picture: retail's 32 drawn at the larger of the interface's
/// scale and the display's own, so it grows with the interface and is never smaller than the
/// system sizes a 32-pixel cursor, times the player's Cursor Size (`size`). macOS draws a
/// picture's pixels as points (`in_points`), so there the picture is that many of the window's
/// pixels divided by the display's scale.
#[must_use]
pub fn cursor_side(interface: f32, size: f32, display: f64, in_points: bool) -> u32 {
    let display = if display.is_finite() {
        display.clamp(1.0, 8.0)
    } else {
        1.0
    };
    let interface = if interface.is_finite() {
        f64::from(interface)
    } else {
        1.0
    };
    let size = if size.is_finite() {
        f64::from(size).clamp(LEAST_CURSOR_SIZE, MOST_CURSOR_SCALE)
    } else {
        1.0
    };
    let pixels = (interface.max(1.0).max(display) * size).min(MOST_CURSOR_SCALE);
    let side = f64::from(pyreal_codecs::cursor::CURSOR_EXTENT) * pixels
        / if in_points { display } else { 1.0 };
    u32::try_from(pyreal_primitives::num::to_i32_f64(side.round())).unwrap_or(0)
}

/// The smallest Cursor Size: three quarters of retail's 32 pixels at the least.
const LEAST_CURSOR_SIZE: f64 = 0.75;

/// The most window pixels a cursor's pixel is drawn at.
const MOST_CURSOR_SCALE: f64 = 6.0;

impl DesktopWindow {
    /// The window system's pixels one of the client's units takes on the game window now.
    fn pixels_per_unit(&self) -> f64 {
        self.units
            .view()
            .pixels_per_unit(self.window.scale_factor())
    }

    /// Make the window system's cursor from `picture`; `None` while the event loop is draining,
    /// which no caller does.
    #[must_use]
    pub fn make_cursor(&self, picture: CursorPicture) -> Option<HostCursor> {
        let event_loop = self.event_loop.try_borrow().ok()?;
        Some(HostCursor(event_loop.create_custom_cursor(picture.0)))
    }

    /// Make `cursor` the pointer's image over the window's client area.
    ///
    /// The window system keeps it there: on Windows the window answers every `WM_SETCURSOR` in
    /// the client area with it, and the frame and border keep the system's sizing cursors; X11,
    /// Wayland and macOS attach it to the window's surface.
    pub fn set_cursor(&self, cursor: &HostCursor) {
        self.window.set_cursor(cursor.0.clone());
    }

    /// The window's scale factor: its monitor's pixels to the point, as the desktop is set.
    #[must_use]
    pub fn scale_factor(&self) -> f64 {
        self.window.scale_factor()
    }

    /// Whether the window system reads a cursor's picture with its colours premultiplied by their
    /// alpha: macOS and X11 do; Windows and Wayland take them straight.
    #[must_use]
    pub fn cursor_premultiplied(&self) -> bool {
        cfg!(target_os = "macos") || is_x11(&self.window)
    }

    /// Whether the window keeps the pointer on its screen while full screen: the player's Keep
    /// Pointer on Game Screen. Followed after the next drain.
    pub fn keep_pointer_on_game_screen(&self, keep: bool) {
        self.keep_pointer_chosen.set(keep);
    }

    /// Hide the pointer and hold it still for a camera drag, where it is at `at` in client
    /// pixels. While it is held the window reports the mouse's movement
    /// ([`HostEvent::PointerMotion`]) and not the pointer's.
    ///
    /// Where the window system lets the client place the pointer (Windows, macOS, X11) it is held
    /// as the final client held it under mouse look: hidden, put in the middle of the window and
    /// put back there after every drain in which it moved, its movement read off the window's
    /// reports of it ([`PutBack`]), so it turns the camera at the pointer's own speed and
    /// acceleration. On X11 it is also kept inside the window meanwhile, the window system placing
    /// it in its own time. Where the pointer cannot be placed (Wayland) it is locked where it is,
    /// and its movement is the mouse's own. `false` when the window system can do neither.
    pub fn hold_pointer(&self, at: (f64, f64)) -> bool {
        use winit::window::CursorGrabMode;
        if self.hold.get() != Hold::Free {
            return true;
        }
        // The drag holds the pointer its own way; on Windows a hidden pointer kept in the window
        // would be held in its middle, with no movement to read.
        self.lift_fence();
        let window = &self.window;
        let hold = if is_wayland(window) {
            if window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                return false;
            }
            window.set_cursor_visible(false);
            Hold::Locked
        } else {
            let at_once = !is_x11(window);
            // Not on Windows: there a hidden pointer kept inside the window is held in its middle
            // by the window system, which would leave no movement to read.
            let kept_inside = !at_once && window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
            let size = window.inner_size();
            let middle = (f64::from(size.width / 2), f64::from(size.height / 2));
            // The hold is the window system's business: its own pixels from here on.
            let units = self.units.view();
            let at = units.pixels(at, window.scale_factor());
            let (put_back, now) = PutBack::new(at, middle, at_once);
            window.set_cursor_visible(false);
            if let Some((x, y)) = now {
                if window
                    .set_cursor_position(winit::dpi::PhysicalPosition::new(x, y))
                    .is_err()
                {
                    window.set_cursor_visible(true);
                    if kept_inside {
                        let _ = window.set_cursor_grab(CursorGrabMode::None);
                    }
                    return false;
                }
            }
            Hold::PutBack(put_back)
        };
        self.hold.set(hold);
        tracing::debug!("pointer held for a camera drag: {hold:?}");
        true
    }

    /// Put a held pointer back in the middle of the window, after a drain in which it moved.
    fn put_pointer_back(&self) {
        let Hold::PutBack(mut put_back) = self.hold.get() else {
            return;
        };
        if let Some((x, y)) = put_back.put_back() {
            let _ = self
                .window
                .set_cursor_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        self.hold.set(Hold::PutBack(put_back));
    }

    /// Stop holding the pointer and show it again, put at `at` in client pixels first when
    /// given. Nothing when the pointer is not held.
    pub fn let_pointer_go(&self, at: Option<(f64, f64)>) {
        use winit::window::CursorGrabMode;
        if self.hold.replace(Hold::Free) == Hold::Free {
            return;
        }
        let units = self.units.view();
        let at = at.map(|at| units.pixels(at, self.window.scale_factor()));
        let put = |at: Option<(f64, f64)>| {
            if let Some((x, y)) = at {
                let _ = self
                    .window
                    .set_cursor_position(winit::dpi::PhysicalPosition::new(x, y));
            }
        };
        // Put there while it is still locked as well, for a window system that places a locked
        // pointer only by where it is to appear when it is let go.
        put(at);
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        put(at);
        self.window.set_cursor_visible(true);
    }

    /// Whether the window holds the pointer locked, its movement the mouse's own.
    fn holds_pointer_locked(&self) -> bool {
        self.hold.get() == Hold::Locked
    }

    /// Keep the pointer inside the window or let it go, as [`super::fence`] says for the window
    /// now. On a Mac the window system is asked nothing: the window puts the pointer back itself
    /// ([`Self::pointer_back_inside`]).
    fn keep_pointer_on_screen(&self) {
        use super::fence::{fence_step, Fence, FenceStep, Now, WARPS_BACK};
        use winit::window::CursorGrabMode;
        let window = &self.window;
        let now = Now {
            chosen: self.keep_pointer_chosen.get(),
            full_screen: window.fullscreen().is_some(),
            focused: window.has_focus(),
            held: self.hold.get() != Hold::Free,
            popped_out: self.popouts.borrow().any_open(),
        };
        let size = window.inner_size();
        let area = (
            window.inner_position().ok().map(|p| (p.x, p.y)),
            (size.width, size.height),
        );
        let at = std::time::Instant::now();
        match fence_step(self.fence.get(), now, area, cfg!(windows), at) {
            FenceStep::Keep => {}
            FenceStep::Lift => self.lift_fence(),
            FenceStep::Forget => self.fence.set(Fence::Off),
            FenceStep::Put if WARPS_BACK => {
                if self.fence.replace(Fence::On(area)) == Fence::Off {
                    tracing::debug!("pointer kept in the full-screen window");
                }
            }
            FenceStep::Put => match window.set_cursor_grab(CursorGrabMode::Confined) {
                Ok(()) => {
                    if self.fence.replace(Fence::On(area)) == Fence::Off {
                        tracing::debug!("pointer kept in the full-screen window");
                    }
                }
                Err(e) => {
                    tracing::debug!("pointer not kept in the full-screen window: {e}");
                    self.fence.set(Fence::Refused(at));
                }
            },
        }
    }

    /// Let go of a pointer kept inside the window. Nothing when it is not kept.
    fn lift_fence(&self) {
        use super::fence::Fence;
        if matches!(self.fence.replace(Fence::Off), Fence::On(_)) {
            if super::fence::WARPS_BACK {
                return;
            }
            let _ = self
                .window
                .set_cursor_grab(winit::window::CursorGrabMode::None);
            tracing::debug!("pointer let go of by the full-screen window");
        }
    }

    /// On a Mac, put a pointer kept in the window back at its edge when it goes past it: on
    /// leaving the window, to where it was last inside, and on a drag past the edge, to the
    /// nearest point inside. `true` when it left the window, which is then not reported.
    fn pointer_back_inside(&self, seen: Seen) -> bool {
        let (to, left) = match seen {
            Seen::PointerAt(at) => {
                self.pointer_at.set(Some(at));
                (at, false)
            }
            Seen::PointerLeft => match self.pointer_at.get() {
                Some(at) => (at, true),
                None => return false,
            },
            _ => return false,
        };
        let kept = matches!(self.fence.get(), super::fence::Fence::On(_));
        if !super::fence::WARPS_BACK || !kept || self.hold.get() != Hold::Free {
            return false;
        }
        let size = self.window.inner_size();
        let back = super::fence::back_inside(to, (size.width, size.height)).unwrap_or(to);
        if left || back != to {
            let _ = self
                .window
                .set_cursor_position(winit::dpi::PhysicalPosition::new(back.0, back.1));
            self.pointer_at.set(Some(back));
        }
        left
    }

    /// What the window makes of one of its events, while it may hold the pointer.
    fn held(&self, event: &winit::event::WindowEvent) -> HeldEvent {
        let seen = Seen::of(event);
        // Let go at once, while the window system still counts the window as the active one.
        if seen == Seen::Away {
            self.lift_fence();
        }
        if self.pointer_back_inside(seen) {
            return HeldEvent::Swallow;
        }
        let mut hold = self.hold.get();
        let held = held_event(&mut hold, seen);
        self.hold.set(hold);
        if held == HeldEvent::LetGo {
            self.let_pointer_go(None);
        }
        held
    }
}

/// Let go of a pointer held for a camera drag or kept in the window this thread opened, leaving it
/// where it is: before the operating system's own modal box takes the pointer.
pub fn let_go_of_pointer() {
    let window =
        CURSOR_WINDOW.with(|w| w.borrow().as_ref().and_then(|(_, window)| window.upgrade()));
    if let Some(window) = window {
        window.let_pointer_go(None);
        window.lift_fence();
    }
}

std::thread_local! {
    /// The window this thread opened, by its [`WindowHost::raw_handle`], for the cursor images.
    static CURSOR_WINDOW: std::cell::RefCell<Option<(isize, std::rc::Weak<DesktopWindow>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The window opened on this thread whose [`WindowHost::raw_handle`] is `handle`, for the cursor
/// images to put cursors on. The host is handed the handle, not the window, so this is how the
/// cursor images reach it. It is a weak reference: the window closes when its [`WinitWindow`] is
/// dropped, whoever still holds cursors for it.
#[must_use]
pub fn cursor_window(handle: isize) -> Option<std::rc::Weak<DesktopWindow>> {
    CURSOR_WINDOW.with(|w| {
        w.borrow()
            .as_ref()
            .filter(|(h, window)| *h == handle && window.strong_count() > 0)
            .map(|(_, window)| window.clone())
    })
}

/// The window, its event loop, and the swap chain's handle.
pub struct WinitWindow {
    shared: std::rc::Rc<DesktopWindow>,
    /// Where the drain puts its events. See the module documentation.
    events: WindowEvents,
    /// Whether this module, rather than the window system's backend, keeps the fixed window's
    /// size and size limits: true on Wayland. See [`resize_fixed_window`].
    pins_size_limits: bool,
    /// The windowed size last asked for, and what is left of its second ask.
    held: HeldSize,
    /// What the client last drew in.
    view: std::cell::Cell<ClientUnits>,
    /// Where the window last stood when not full screen.
    before_own_full_screen: std::cell::Cell<Option<Rect>>,
    /// When the window system was asked for full screen of its own, while it may still be on
    /// its way there.
    entering_own_full_screen: std::cell::Cell<Option<std::time::Instant>>,
    /// Whether the client was last told the window is the active one.
    focused: std::cell::Cell<bool>,
    /// The presentation the last frame's drain kept, for a drain between frames.
    presentation: std::cell::Cell<(Option<winit::dpi::PhysicalSize<u32>>, bool)>,
    /// The waits that drained the window system's messages since the last frame's drain.
    drained_by_wait: DrainedByWait,
    /// Whether this is a window the player sizes, down to a login size, and the size it closed
    /// at is theirs to keep (client divergence CD-resizable-window).
    player_sizes: bool,
    /// Whether the player can resize the window now.
    drags: std::cell::Cell<bool>,
    /// The player's `UserPreferences.ini`, saved when the window system ends the process.
    preferences_file: std::path::PathBuf,
}

/// What the client counts a window's size and the pointer in.
///
/// Everywhere but one this is the window system's pixels (client divergence CD-004), and they are
/// what the back buffer is drawn at. A Mac's Retina screen has two of them to the point, so there
/// a window [`crate::Product::SIZE_IN_POINTS`] counts points (client divergence
/// CD-mac-window-goes-by-points): it opens as large as on any other screen, the picture is drawn at
/// that size and the window system scales it to fill the window. The window's place on the screen
/// is the window system's pixels either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientUnits {
    Pixels,
    Points,
    /// A share of the window system's pixels, in percent.
    Share(u32),
}

impl ClientUnits {
    fn of(look: &WindowLook) -> Self {
        if look.in_points {
            Self::Points
        } else {
            Self::Pixels
        }
    }

    /// What the client draws and takes the pointer in: a window goes by points, but the
    /// interface, which sizes itself to what it is given, is drawn at all of the window's own
    /// pixels.
    fn view(self) -> Self {
        self.view_of(true, pyreal_client_contract::options::render_scale::ALL)
    }

    const fn view_of(self, sizes_itself: bool, percent: u32) -> Self {
        match self {
            Self::Points if sizes_itself => Self::Share(percent),
            other => other,
        }
    }

    /// A client size, as the window system is asked for it.
    fn size(self, (width, height): (u32, u32)) -> winit::dpi::Size {
        match self {
            Self::Pixels => winit::dpi::PhysicalSize::new(width, height).into(),
            Self::Points | Self::Share(_) => winit::dpi::LogicalSize::new(width, height).into(),
        }
    }

    /// The window system's `size` at `scale`, as the client counts it.
    fn client_size(self, size: winit::dpi::PhysicalSize<u32>, scale: f64) -> (u32, u32) {
        match self {
            Self::Pixels => (size.width, size.height),
            Self::Points => {
                let size = size.to_logical::<u32>(scale);
                (size.width, size.height)
            }
            Self::Share(percent) => {
                let share = |v: u32| {
                    u32::try_from((u64::from(v) * u64::from(percent) + 50) / 100)
                        .unwrap_or(u32::MAX)
                };
                (share(size.width), share(size.height))
            }
        }
    }

    /// The window system's pointer position at `scale`, as the client counts it.
    fn pointer(self, (x, y): (f64, f64), scale: f64) -> (f64, f64) {
        match self {
            Self::Pixels => (x, y),
            Self::Points => (x / scale, y / scale),
            Self::Share(percent) => {
                let share = f64::from(percent) / 100.0;
                (x * share, y * share)
            }
        }
    }

    /// A pointer position the client counts, in the window system's pixels at `scale`.
    fn pixels(self, (x, y): (f64, f64), scale: f64) -> (f64, f64) {
        match self {
            Self::Pixels => (x, y),
            Self::Points => (x * scale, y * scale),
            Self::Share(percent) => {
                let share = f64::from(percent.max(1)) / 100.0;
                (x / share, y / share)
            }
        }
    }

    /// The window system's pixels one of the client's units takes, at `scale`.
    fn pixels_per_unit(self, scale: f64) -> f64 {
        self.pixels((1.0, 1.0), scale).0
    }

    /// One host event as the client counts it.
    fn host_event(self, event: HostEvent, scale: f64) -> HostEvent {
        match event {
            HostEvent::CursorMoved { x, y } => {
                let (x, y) = self.pointer((x, y), scale);
                HostEvent::CursorMoved { x, y }
            }
            HostEvent::Touch { id, phase, x, y } => {
                let (x, y) = self.pointer((x, y), scale);
                HostEvent::Touch { id, phase, x, y }
            }
            other => other,
        }
    }
}

/// What a size change of the fixed-size window touches: its size limits, its size, as the client
/// counts it, and its full-screen state. [`Counted`] is the real one; the tests model a compositor.
trait FixedSizeWindow {
    /// Hold the window's smallest and largest client size at `size`, or release them (`None`).
    fn set_size_limits(&self, size: Option<(u32, u32)>);
    /// Ask for a client size; answers the size the window has after asking.
    fn request_client_size(&self, size: (u32, u32)) -> (u32, u32);
    /// Whether the window system last configured the window full screen.
    fn is_full_screen(&self) -> bool;
    /// Ask the window system to make the window full screen, or to stop making it so.
    fn set_full_screen(&self, full_screen: bool);
}

/// What this module remembers about the fixed window's size from one frame to the next.
#[derive(Debug, Default)]
struct HeldSize {
    /// The windowed client size last asked for; `None` while the window is full screen.
    requested: std::cell::Cell<Option<(u32, u32)>>,
    /// How many more times a resize to another size is answered by asking for `requested` again.
    asks_left: std::cell::Cell<u8>,
    /// Whether full screen was asked for and not yet left. The window system may not have
    /// answered that request yet, so its own state is not enough to decide there is nothing to
    /// leave.
    full_screen_asked: std::cell::Cell<bool>,
}

/// Give the window the player cannot resize a new client size.
///
/// On Wayland a window that is not resizable is one whose smallest and largest size are both held
/// at its size, and the backend sets them once, when the window is created. A size request there
/// commits the new size with the limits still saying the old one, and the compositor answers by
/// configuring the window back to it. So there (`pin_limits`) the limits move to the new size
/// first, in the same commit as the size, and one answer at a different size is met by asking
/// again ([`settle_resized`]). On X11 the backend moves the limits itself with each request, and
/// Windows and macOS keep no such limits for a fixed window, so elsewhere the request alone is
/// enough.
fn resize_fixed_window(
    window: &impl FixedSizeWindow,
    held: &HeldSize,
    size: (u32, u32),
    pin_limits: bool,
) -> (u32, u32) {
    held.requested.set(Some(size));
    held.asks_left.set(u8::from(pin_limits));
    if pin_limits {
        window.set_size_limits(Some(size));
    }
    window.request_client_size(size)
}

/// Enter or leave full screen.
///
/// Entering releases the size limits this module holds (`pin_limits`), so the monitor's size is
/// not refused as larger than the windowed one; leaving puts them back, through
/// [`resize_fixed_window`].
///
/// **On Wayland a window that is not full screen is not asked to leave it.** Every windowed
/// presentation change passes through here, and a compositor may answer a request to leave full
/// screen with a configure event whatever the window's state; KWin does. While that configure is
/// outstanding the compositor disregards the size the window commits, and the configure then
/// carries the size the compositor last knew, which the backend applies as it arrives: the size
/// asked for in the same frame is undone. Elsewhere the request is made as it always was.
fn set_fixed_window_full_screen(
    window: &impl FixedSizeWindow,
    held: &HeldSize,
    full_screen: bool,
    pin_limits: bool,
) {
    if full_screen {
        if pin_limits {
            window.set_size_limits(None);
        }
        held.requested.set(None);
        held.full_screen_asked.set(true);
        window.set_full_screen(true);
        return;
    }
    if pin_limits && !held.full_screen_asked.get() && !window.is_full_screen() {
        tracing::debug!("windowed already; not asked to leave full screen");
        return;
    }
    held.full_screen_asked.set(false);
    window.set_full_screen(false);
}

/// The window system resized the window to `size`; answers the size the window has now.
///
/// Where this module holds the window's size (`pin_limits`), a windowed resize to a size other
/// than the one last asked for is met by asking for that size again, once per request. That is the
/// compositor's answer to the window leaving full screen: it restores the windowed size it knew,
/// and the size asked for in the same change could not be applied while the window was still full
/// screen. The single ask bounds it: a compositor that answers again with its own size is
/// believed. A zero size (a minimised window) is not a resize.
fn settle_resized(
    window: &impl FixedSizeWindow,
    held: &HeldSize,
    size: (u32, u32),
    pin_limits: bool,
) -> (u32, u32) {
    let Some(requested) = held.requested.get() else {
        return size;
    };
    if size == requested || size.0 == 0 || size.1 == 0 {
        return size;
    }
    if pin_limits && held.asks_left.get() > 0 {
        held.asks_left.set(held.asks_left.get() - 1);
        window.set_size_limits(Some(requested));
        let applied = window.request_client_size(requested);
        tracing::debug!(
            "window resized to {}x{}, not the {}x{} requested; asked again, {}x{} answered",
            size.0,
            size.1,
            requested.0,
            requested.1,
            applied.0,
            applied.1
        );
        return applied;
    }
    tracing::debug!(
        "window resized to {}x{}, not the {}x{} requested; kept",
        size.0,
        size.1,
        requested.0,
        requested.1
    );
    size
}

/// A window, with what the client counts its size in.
struct Counted<'w> {
    window: &'w winit::window::Window,
    units: ClientUnits,
}

impl FixedSizeWindow for Counted<'_> {
    fn set_size_limits(&self, size: Option<(u32, u32)>) {
        let size = size.map(|size| self.units.size(size));
        self.window.set_min_inner_size(size);
        self.window.set_max_inner_size(size);
    }

    fn request_client_size(&self, size: (u32, u32)) -> (u32, u32) {
        let applied = self
            .window
            .request_inner_size(self.units.size(size))
            .unwrap_or_else(|| self.window.inner_size());
        self.units.client_size(applied, self.window.scale_factor())
    }

    fn is_full_screen(&self) -> bool {
        self.window.fullscreen().is_some()
    }

    /// `Fullscreen::Borderless(None)` is "the monitor this window is on", which is the one thing
    /// the three backends agree on and the one thing the style-and-rectangle route could not
    /// express. `None` for the monitor rather than a handle: on Wayland the window does not know
    /// which output it is on, and letting the compositor decide is the correct answer there.
    fn set_full_screen(&self, full_screen: bool) {
        if full_screen && !display_answers(self.window) {
            tracing::warn!("no display to go full screen on; the window stays as it is");
            return;
        }
        self.window
            .set_fullscreen(full_screen.then_some(winit::window::Fullscreen::Borderless(None)));
    }
}

/// Whether `window` is a Wayland surface: the one backend whose size requests leave a fixed
/// window's size limits where they were, and whose compositor may undo a size asked for in the
/// same frame as a request to leave full screen.
fn is_wayland(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    window
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

impl WinitWindow {
    /// Shows the window if it was made hidden (on Windows, until it has something to show). A
    /// window system that cannot say whether it is shown is left as it is.
    fn show(&self) {
        if self.shared.window.is_visible() == Some(false) {
            self.shared.window.set_visible(true);
        }
    }

    /// Where the window stands now, as the window system says.
    fn placed_rect(&self) -> Option<Rect> {
        let p = self.shared.window.outer_position().ok()?;
        let o = self.shared.window.outer_size();
        Some(Rect {
            left: p.x,
            top: p.y,
            right: p.x + i32::try_from(o.width).unwrap_or(0),
            bottom: p.y + i32::try_from(o.height).unwrap_or(0),
        })
    }

    /// What the client is to be told of being the active one after a drain onto `queue`: it is
    /// while any of its windows is, so leaving the game window for a popped-out one lets go of
    /// the keys held and leaves the client active.
    fn follow_focus(&self, queue: &mut Vec<HostEvent>, a_frames_drain: bool) {
        let popouts = self.shared.popouts.borrow();
        // On a Mac, a window that becomes the active one as it starts up can go unsaid.
        if (a_frames_drain && cfg!(target_os = "macos")) || popouts.used() {
            let now = self.shared.window.has_focus() || popouts.focused();
            let (told, tell) = focus_to_tell(self.focused.get(), queue, now);
            self.focused.set(told);
            held_keys::pass(tell.map(HostEvent::Focused), queue);
        } else {
            self.focused.set(last_focus(self.focused.get(), queue));
        }
    }

    fn counted(&self) -> Counted<'_> {
        Counted {
            window: &self.shared.window,
            units: self.shared.units,
        }
    }
}

impl std::fmt::Debug for WinitWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinitWindow")
            .field("window", &self.shared.window.id())
            .finish()
    }
}

/// What a product's window wears: its title, its icon and, on Linux, its application id.
#[derive(Debug, Clone, Copy)]
pub struct WindowLook {
    /// The title, before the account name the title adds (`Config::window_title_for`).
    pub title: &'static str,
    /// The icon, as an 8-bit RGBA PNG, for the window systems that take one as pixels. (Windows
    /// takes the executable's own icon resource instead, and macOS the application bundle's.)
    pub icon_png: &'static [u8],
    /// The picture the window shows until the first frame, as a PNG ([`crate::Product::SPLASH_PNG`]).
    pub splash_png: Option<&'static [u8]>,
    /// The application id the desktop finds the window's `.desktop` entry by, on Linux.
    pub app_id: &'static str,
    /// Whether the player can resize and maximise the window ([`crate::Product::RESIZABLE`]).
    pub resizable: bool,
    /// Where a resizable window stops and what holds it ([`crate::Product::LOGIN_SIZE`]).
    pub login_size: Option<(u32, u32)>,
    /// Whether the client counts the window in points ([`crate::Product::SIZE_IN_POINTS`]).
    pub in_points: bool,
}

/// The window the startup sequence asks for, on `monitor`.
fn window_attributes(
    cfg: &pyreal_client_runtime::config::Config,
    look: &WindowLook,
    monitor: Option<&winit::monitor::MonitorHandle>,
) -> winit::window::WindowAttributes {
    use winit::window::{WindowButtons, WindowLevel};

    // The documented style is 0x12CA0000 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX |
    // WS_CLIPCHILDREN | WS_VISIBLE. **There is no WS_THICKFRAME and no WS_MAXIMIZEBOX**,
    // which is why the client's window procedure has no size handling; `with_resizable(false)` drops both and
    // `with_enabled_buttons` keeps close and minimise. A window the product makes resizable
    // (client divergence CD-resizable-window) has both.
    //
    // The size is the client area: startup requests 800x600 and then adds the
    // frame metrics to reach the outer size (`window_proc::outer_size`), which is what
    // `with_inner_size` asks winit to do.
    //
    // **The window is created windowed, whatever `Display.FullScreen` says**, and that is
    // the original startup order rather than a departure from it. The initial window request asks for
    // a window whenever the windowed flag is set, which it is on the default path, so the window always
    // comes up framed. The later display-preference load ->
    // graphics-engine startup handing D3D9 a `Windowed = FALSE` presentation that makes the
    // **D3D9 runtime** restyle and resize it afterwards.
    //
    // This build goes one step further on purpose: full screen is applied once a screen that
    // allows it is shown -- the world, or under Horizon its first screen, which it draws at the
    // player's own size -- and a screen held at the login size (the modern and classic
    // interfaces' login, character select and intro) is windowed.
    // `App::follow_gameplay_full_screen` is the other half; this function's job is only to not
    // pre-empt it, so `cfg.display.full_screen` is *not* read here.
    let screen = monitor_metrics(monitor, (0, 0, 0));
    let place = pyreal_client_contract::window_proc::placement(
        false,
        true,
        i32::try_from(cfg.width).unwrap_or(i32::MAX),
        i32::try_from(cfg.height).unwrap_or(i32::MAX),
        &screen,
    );
    let units = ClientUnits::of(look);
    // **A declared divergence** (client divergence CD-006). The original window title is a
    // fixed constant and never changes; this build puts the
    // account on it, because several clients are often up at once on one machine -- for
    // example a two-account test of trade or housing -- and the task bar is the only place
    // that tells them apart. See `Config::window_title`.
    let mut attributes = winit::window::Window::default_attributes()
        .with_title(cfg.window_title_for(look.title))
        .with_inner_size(units.size((cfg.width, cfg.height)))
        .with_resizable(look.resizable)
        .with_maximized(false)
        .with_enabled_buttons(if look.resizable {
            WindowButtons::all()
        } else {
            WindowButtons::CLOSE | WindowButtons::MINIMIZE
        })
        .with_window_level(if place.topmost {
            // `SetWindowPos(hWnd, HWND_TOPMOST, ...)` — startup step 10 and the presentation
            // change's final call both do this in full screen.
            //
            // **Unreachable by design.** This build does not keep the window topmost:
            // `window_proc::placement` answers `topmost: false` in both modes. The arm is kept
            // because it is the one line that would restore the retail behaviour if that choice
            // is reversed. Do not delete the field.
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        })
        .with_decorations(place.style & pyreal_client_contract::window_proc::WS_POPUP == 0)
        // On Windows the window is shown with something on it, never standing empty and white:
        // with the product's splash painted the moment it is made ([`open_window`]), or else once
        // there is a device to draw on it, or by the first frame ([`WinitWindow::show`]).
        // Elsewhere it is shown at once: an X11 window not yet mapped can hold up the first
        // present that would show it.
        .with_visible(!cfg!(windows));
    if let (true, Some((w, h))) = (look.resizable, look.login_size) {
        attributes = attributes.with_min_inner_size(units.size((w, h)));
    }
    // After the rest of the attributes: the icon is the window's, so it has to be on the
    // attributes winit creates the window from.
    with_application_icon(attributes, look)
}

/// Whether one of `screens` (left, top, width, height) holds a point of a window's title bar whose
/// top left is at `(x, y)`.
pub fn shown_on(screens: &[(i32, i32, u32, u32)], x: i32, y: i32) -> bool {
    let (px, py) = (i64::from(x) + 40, i64::from(y) + 10);
    screens.iter().any(|&(l, t, w, h)| {
        let (l, t) = (i64::from(l), i64::from(t));
        px >= l && py >= t && px < l + i64::from(w) && py < t + i64::from(h)
    })
}

/// A window position as a place is kept between runs: in points on a Mac (`scale` the window's),
/// whose screens of different scales share one desktop only in points; in pixels elsewhere.
#[must_use]
pub fn kept_from_physical(at: (i32, i32), scale: f64, points: bool) -> (i32, i32) {
    if !points || !(scale.is_finite() && scale > 0.0) {
        return at;
    }
    let p = winit::dpi::PhysicalPosition::new(at.0, at.1).to_logical::<f64>(scale);
    (
        pyreal_primitives::num::to_i32_f64(p.x.round()),
        pyreal_primitives::num::to_i32_f64(p.y.round()),
    )
}

/// A screen (left, top, width, height) in the units a place is kept in; `scale` is the screen's.
#[must_use]
pub fn screen_in_kept_units(
    position: (i32, i32),
    size: (u32, u32),
    scale: f64,
    points: bool,
) -> (i32, i32, u32, u32) {
    if !points || !(scale.is_finite() && scale > 0.0) {
        return (position.0, position.1, size.0, size.1);
    }
    let (x, y) = kept_from_physical(position, scale, true);
    let s = winit::dpi::PhysicalSize::new(size.0, size.1).to_logical::<u32>(scale);
    (x, y, s.width, s.height)
}

/// Where the window goes for a place kept between runs.
#[must_use]
pub fn kept_to_position(at: (i32, i32), points: bool) -> winit::dpi::Position {
    if points {
        winit::dpi::LogicalPosition::new(f64::from(at.0), f64::from(at.1)).into()
    } else {
        winit::dpi::PhysicalPosition::new(at.0, at.1).into()
    }
}

/// Whether where the window stands now is its windowed place: not full screen, and not on the way
/// there (`entering`, how long since the window system was asked), when it may already stand at
/// the screen's corner.
#[must_use]
pub fn keeps_windowed_place(full_screen: bool, entering: Option<std::time::Duration>) -> bool {
    /// Long enough for the window system's own full-screen move.
    const ENTERING: std::time::Duration = std::time::Duration::from_secs(5);
    !full_screen && entering.is_none_or(|t| t > ENTERING)
}

#[cfg(test)]
mod kept_place_tests {
    use super::*;

    /// A Retina laptop (2x) with a 1x screen to its right, as winit reports them on a Mac:
    /// positions are the points times each screen's own scale, so the two overlap in pixels.
    const LAPTOP: ((i32, i32), (u32, u32), f64) = ((0, 0), (3024, 1964), 2.0);
    const EXTERNAL: ((i32, i32), (u32, u32), f64) = ((1512, 0), (2560, 1440), 1.0);

    #[test]
    fn a_place_kept_on_a_1x_screen_beside_a_retina_laptop_comes_back_there() {
        let screens: Vec<_> = [LAPTOP, EXTERNAL]
            .iter()
            .map(|&(p, s, k)| screen_in_kept_units(p, s, k, true))
            .collect();
        assert_eq!(screens, [(0, 0, 1512, 982), (1512, 0, 2560, 1440)]);
        // On the external screen, at 1x.
        let kept = kept_from_physical((1600, 100), 1.0, true);
        assert_eq!(kept, (1600, 100));
        assert!(shown_on(&screens, kept.0, kept.1));
        assert_eq!(
            kept_to_position(kept, true),
            winit::dpi::LogicalPosition::new(1600.0, 100.0).into()
        );
        // On the laptop, at 2x.
        let kept = kept_from_physical((400, 200), 2.0, true);
        assert_eq!(kept, (200, 100));
        assert_eq!(
            kept_to_position(kept, true),
            winit::dpi::LogicalPosition::new(200.0, 100.0).into()
        );
        // Elsewhere the desktop is one of pixels, and a place is kept in them.
        assert_eq!(kept_from_physical((400, 200), 2.0, false), (400, 200));
        assert_eq!(
            screen_in_kept_units((1512, 0), (2560, 1440), 1.0, false),
            (1512, 0, 2560, 1440)
        );
    }

    /// On the way to full screen the window may already stand at the screen's corner: that is not
    /// its windowed place. A request the window system never carries out is given up on.
    #[test]
    fn the_way_to_full_screen_is_not_the_windowed_place() {
        use std::time::Duration;
        assert!(keeps_windowed_place(false, None));
        assert!(!keeps_windowed_place(true, None));
        assert!(!keeps_windowed_place(
            false,
            Some(Duration::from_millis(300))
        ));
        assert!(keeps_windowed_place(false, Some(Duration::from_secs(10))));
    }
}

#[cfg(test)]
mod shown_tests {
    #[test]
    fn a_window_shows_where_a_screen_holds_its_title_bar_and_not_where_one_is_gone() {
        let screens = [(0, 0, 3024, 1964), (-2560, -200, 2560, 1440)];
        assert!(super::shown_on(&screens, 100, 50));
        assert!(
            super::shown_on(&screens, -1200, 300),
            "on the second screen"
        );
        assert!(
            !super::shown_on(&screens, -5000, 300),
            "a screen since unplugged"
        );
        assert!(!super::shown_on(&screens[..1], -1200, 300));
    }
}

/// The product's splash as the window system paints it with no graphics device: rows from the
/// top in blue, green, red and one unused byte, with the colour round it where the window is not
/// its shape (the mean of its edge, as the device's splash takes it).
struct SplashPicture {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    round: (u8, u8, u8),
}

impl SplashPicture {
    /// The PNG `png` decoded; `None` (logged) when it will not decode, which only a broken build
    /// could do.
    fn decode(png: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder
            .read_info()
            .map_err(|e| tracing::warn!("splash: {e}"))
            .ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()];
        let frame = reader
            .next_frame(&mut pixels)
            .map_err(|e| tracing::warn!("splash: {e}"))
            .ok()?;
        let step = match frame.color_type {
            png::ColorType::Rgba => 4,
            png::ColorType::Rgb => 3,
            other => {
                tracing::warn!("splash: expected RGB or RGBA, got {other:?}");
                return None;
            }
        };
        let (w, h) = (frame.width as usize, frame.height as usize);
        let rgb = pixels.get(..w * h * step)?;
        let mut bgra = Vec::with_capacity(w * h * 4);
        let (mut sum, mut n) = ([0u64; 3], 0u64);
        for (i, t) in rgb.chunks_exact(step).enumerate() {
            bgra.extend_from_slice(&[t[2], t[1], t[0], 0]);
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                for (s, c) in sum.iter_mut().zip(t) {
                    *s += u64::from(*c);
                }
                n += 1;
            }
        }
        let mean = |s: u64| u8::try_from(s / n.max(1)).unwrap_or(u8::MAX);
        Some(Self {
            width: frame.width,
            height: frame.height,
            bgra,
            round: (mean(sum[0]), mean(sum[1]), mean(sum[2])),
        })
    }

    /// Shows `window` (made hidden on Windows) with the picture painted on it at once. What it
    /// paints stays until the device's own splash takes over.
    fn show_on(&self, window: &winit::window::Window) {
        let Ok(handle) = isize::try_from(u64::from(window.id())) else {
            return;
        };
        window.set_visible(true);
        let picture = pyreal_console::Picture {
            width: self.width,
            height: self.height,
            bgra: &self.bgra,
        };
        if !pyreal_console::paint_picture(handle, &picture, self.round) {
            tracing::debug!("splash: the window system would not paint it");
        }
    }
}

/// How long the startup sequence waits for the window system to let it make its window.
const OPEN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

/// The startup sequence's window-creation half.
///
/// The window is made inside the event loop, when the loop reports itself running (`resumed`),
/// which every desktop backend does on the first drain; the events the new window raises while
/// that drain lasts -- its first focus, its first size -- are queued as any later drain's are.
///
/// # Errors
/// The window system's reason when the event loop or the window cannot be created. `App` turns it
/// into a `StartupError::Device`.
pub fn open_window(
    cfg: &pyreal_client_runtime::config::Config,
    look: &WindowLook,
    events: WindowEvents,
) -> Result<WinitWindow, String> {
    use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};

    // The splash, decoded while the event loop and the window are made; painted on the window the
    // moment it exists, long before there is a graphics device to draw with (Windows only: see
    // `with_visible` in [`window_attributes`]).
    let splash = look.splash_png.filter(|_| cfg!(windows)).and_then(|png| {
        std::thread::Builder::new()
            .name("splash".into())
            .spawn(move || SplashPicture::decode(png))
            .ok()
    });

    let mut builder = winit::event_loop::EventLoop::builder();
    // Android: the event loop runs on the activity `android_main` was given.
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        builder.with_android_app(
            crate::ANDROID_APP
                .get()
                .cloned()
                .ok_or_else(|| "no Android app handle".to_owned())?,
        );
    }
    // **A deliberate modernization** (client divergence CD-004). Display resolutions name
    // physical client pixels, not retail's DPI-virtualized logical pixels. winit's
    // Windows backend enables per-monitor awareness (V2 when available) before creating
    // the window; a window counted in pixels ([`ClientUnits`]) then means the same pixels as the
    // back buffer. X11, Wayland and macOS report physical pixels through `inner_size`
    // without being asked.
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_dpi_aware(true);
    }
    // On macOS the app would be made active as it finishes launching, over whatever is in front:
    // it takes the front only when the app in front started it ([`super::front`]).
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        builder.with_activate_ignoring_other_apps(super::front::started_by_the_front_app());
    }
    let mut event_loop = builder.build().map_err(|e| format!("event loop: {e}"))?;

    let held = HeldSize::default();
    let mut opening = Opening {
        cfg,
        look,
        opened: None,
        queue: Vec::new(),
        held: &held,
    };
    let deadline = std::time::Instant::now() + OPEN_DEADLINE;
    let mut wait = std::time::Duration::ZERO;
    let (window, pins_size_limits) = loop {
        let status = event_loop.pump_app_events(Some(wait), &mut opening);
        if let Some(opened) = opening.opened.take() {
            break opened?;
        }
        if let PumpStatus::Exit(code) = status {
            return Err(format!(
                "window: the event loop ended ({code}) before it was made"
            ));
        }
        if std::time::Instant::now() >= deadline {
            return Err("window: the window system never let the event loop make it".to_string());
        }
        wait = std::time::Duration::from_millis(10);
    };
    events.borrow_mut().append(&mut opening.queue);
    set_application_icon(&window);
    if let Some(picture) = splash.and_then(|t| t.join().ok()).flatten() {
        picture.show_on(&window);
    }

    // The process is DPI-aware (see above), so these are physical pixels; an OS-side query of the
    // window's geometry stays the independent measurement if an external compatibility override
    // prevents the awareness request.
    tracing::debug!(
        "window inner={:?} outer={:?} scale_factor={} (physical-pixel \
         resolutions; per-monitor DPI awareness requested)",
        window.inner_size(),
        window.outer_size(),
        window.scale_factor()
    );

    // The three values startup measures off the window while there is still a frame to
    // measure are read back through the trait, by `App::bring_up`: [`WinitWindow::client_size`],
    // [`WinitWindow::frame_metrics`] and [`WinitWindow::window_rect`], which are those same three
    // expressions and are also what a later frame re-reads.
    let shared = std::rc::Rc::new(DesktopWindow {
        window,
        popouts: std::cell::RefCell::default(),
        event_loop: std::cell::RefCell::new(event_loop),
        hold: std::cell::Cell::new(Hold::Free),
        fence: std::cell::Cell::default(),
        keep_pointer_chosen: std::cell::Cell::new(true),
        pointer_at: std::cell::Cell::new(None),
        units: ClientUnits::of(look),
        packet_woke: std::cell::Cell::new(false),
    });
    let opened = WinitWindow {
        shared,
        events,
        pins_size_limits,
        held,
        player_sizes: look.resizable && look.login_size.is_some(),
        drags: std::cell::Cell::new(look.resizable),
        view: std::cell::Cell::new(ClientUnits::of(look)),
        before_own_full_screen: std::cell::Cell::new(None),
        entering_own_full_screen: std::cell::Cell::new(None),
        focused: std::cell::Cell::new(false),
        presentation: std::cell::Cell::new((None, false)),
        drained_by_wait: DrainedByWait::default(),
        preferences_file: cfg.preferences_file.clone(),
    };
    if let Some(handle) = opened.raw_handle() {
        let weak = std::rc::Rc::downgrade(&opened.shared);
        CURSOR_WINDOW.with(|w| *w.borrow_mut() = Some((handle, weak)));
    }
    Ok(opened)
}

/// The event loop's handler while the window is being made: it makes the window when the loop
/// is running, and routes the window's first events as [`Drain`] routes every later one.
struct Opening<'a> {
    cfg: &'a pyreal_client_runtime::config::Config,
    look: &'a WindowLook,
    /// The window and whether its size limits are held here, or why it could not be made.
    opened: Option<Result<(winit::window::Window, bool), String>>,
    queue: Vec<HostEvent>,
    held: &'a HeldSize,
}

impl winit::application::ApplicationHandler for Opening<'_> {
    fn new_events(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _cause: winit::event::StartCause,
    ) {
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    }

    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.opened.is_some() {
            return;
        }
        let monitor = event_loop.primary_monitor();
        let attributes = window_attributes(self.cfg, self.look, monitor.as_ref());
        self.opened = Some(
            event_loop
                .create_window(attributes)
                .map(|window| {
                    // A window the player resizes holds no limits: they would hold it at its
                    // first size.
                    let pins = is_wayland(&window) && !self.look.resizable;
                    (window, pins)
                })
                .map_err(|e| format!("window: {e}")),
        );
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        let Some(Ok((window, pins))) = &self.opened else {
            return;
        };
        let units = ClientUnits::of(self.look);
        let requested = (units == ClientUnits::Pixels)
            .then(|| winit::dpi::PhysicalSize::new(self.cfg.width, self.cfg.height));
        route_window_event(
            window,
            units,
            self.held,
            *pins,
            (requested, false),
            &mut self.queue,
            event,
        );
    }
}

/// The event loop's handler for one drain: every window event, routed onto the queue, and the
/// mouse's own movement while the window holds the pointer.
struct Drain<'a> {
    shared: &'a DesktopWindow,
    held: &'a HeldSize,
    pins_size_limits: bool,
    /// The client size in the window system's pixels to keep across a scale change (`None` for a
    /// window counted in points, which the window system keeps), and whether the window is full
    /// screen.
    presentation: (Option<winit::dpi::PhysicalSize<u32>>, bool),
    queue: &'a mut Vec<HostEvent>,
    preferences_file: &'a std::path::Path,
    /// Whether the drain waits for messages, up to the pump's timeout, rather than polling.
    waits: bool,
}

impl winit::application::ApplicationHandler for Drain<'_> {
    /// A Mac's Quit (Command-Q, the Dock, logging out) ends the process once the loop is told,
    /// before the client's own shutdown: the preferences are saved now.
    fn exiting(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        if cfg!(target_os = "macos") {
            pyreal_client_runtime::config::save_user_preferences(self.preferences_file, |_| {});
        }
    }

    fn new_events(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _cause: winit::event::StartCause,
    ) {
        event_loop.set_control_flow(if self.waits {
            winit::event_loop::ControlFlow::Wait
        } else {
            winit::event_loop::ControlFlow::Poll
        });
        // The popped-out windows asked for since the last drain, which only a running loop makes.
        if !self.shared.popouts.borrow().to_make() {
            return;
        }
        let main = &self.shared.window;
        for window in
            self.shared
                .popouts
                .borrow_mut()
                .make(event_loop, main, self.shared.pixels_per_unit())
        {
            set_application_icon(window);
        }
    }

    /// The window is made once, by [`open_window`]; a loop resumed later has nothing to make.
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {}

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        // A popped-out window's events are its panel's, never the game window's; but for what
        // is typed in it, which goes the game window's way.
        if window_id != self.shared.window.id() {
            if !self.shared.popouts.borrow_mut().event(window_id, &event) {
                return;
            }
            route_window_event(
                &self.shared.window,
                self.shared.units,
                self.held,
                self.pins_size_limits,
                self.presentation,
                self.queue,
                event,
            );
            return;
        }
        match self.shared.held(&event) {
            HeldEvent::Report | HeldEvent::LetGo => {}
            HeldEvent::Swallow => return,
            HeldEvent::Motion((dx, dy)) => {
                self.queue.push(HostEvent::PointerMotion { dx, dy });
                return;
            }
        }
        route_window_event(
            &self.shared.window,
            self.shared.units,
            self.held,
            self.pins_size_limits,
            self.presentation,
            self.queue,
            event,
        );
    }

    /// The packet watch's wake: a datagram reached the game socket.
    fn user_event(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop, _event: ()) {
        self.shared.packet_woke.set(true);
    }

    /// The mouse's own movement, reported while the window holds the pointer locked, as the
    /// window system reads it off the mouse.
    fn device_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let winit::event::DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if self.shared.holds_pointer_locked() {
                self.queue.push(HostEvent::PointerMotion { dx, dy });
            }
        }
    }
}

/// One window event onto the queue, with the two the window answers itself on the way: a DPI
/// change's size, and a resize the fixed window settles.
///
/// `presentation` is the client size in the window system's pixels to keep across a scale change
/// (`None` for a window counted in points) and whether the window is full screen.
fn route_window_event(
    window: &winit::window::Window,
    units: ClientUnits,
    held: &HeldSize,
    pins_size_limits: bool,
    presentation: (Option<winit::dpi::PhysicalSize<u32>>, bool),
    queue: &mut Vec<HostEvent>,
    mut event: winit::event::WindowEvent,
) {
    let (requested, full_screen) = presentation;
    let units = units.view();
    if let winit::event::WindowEvent::ScaleFactorChanged {
        inner_size_writer, ..
    } = &mut event
    {
        // winit's WM_DPICHANGED default preserves *logical* size. Override it while this writer
        // is live (it expires on callback return), keeping selected physical pixels windowed and
        // the monitor extent borderless. A window counted in points keeps winit's default.
        let size = if full_screen {
            Some(
                window
                    .current_monitor()
                    .and_then(|m| monitor_area(&m))
                    .map_or_else(|| window.inner_size(), |(_, size)| size),
            )
        } else {
            requested
        };
        if let Some(size) = size {
            if let Err(e) = inner_size_writer.request_inner_size(size) {
                tracing::warn!("DPI physical client-size request failed: {e}");
            }
        }
        // Where the size limits are held here, they are held in the old scale's units; hold
        // them again at the same physical size in the new one.
        if let (true, false, Some(requested)) = (pins_size_limits, full_screen, requested) {
            Counted { window, units }.set_size_limits(Some((requested.width, requested.height)));
        }
        set_application_icon(window);
    }
    if let winit::event::WindowEvent::Resized(size) = &event {
        tracing::debug!("window resized to {}x{}", size.width, size.height);
        // The size the window has once the resize is settled, which is what the back buffer
        // must follow: after a second ask it is the one asked for.
        let (width, height) = settle_resized(
            &Counted { window, units },
            held,
            units.client_size(*size, window.scale_factor()),
            pins_size_limits,
        );
        coalesce_resized(queue, width, height);
        return;
    }
    let mut released = Vec::new();
    command_key::let_go(&event, &mut released);
    held_keys::pass(released, queue);
    held_keys::modifiers_seen(&event, queue);
    let scale = window.scale_factor();
    held_keys::pass(
        host_event(&event).map(|e| units.host_event(e, scale)),
        queue,
    );
}

/// What the client has been told of the window being the active one once it reads `drained`,
/// starting from `told`, and what it must be told besides for that to be what the window says now.
fn focus_to_tell(told: bool, drained: &[HostEvent], now: bool) -> (bool, Option<bool>) {
    let told = last_focus(told, drained);
    (now, (told != now).then_some(now))
}

/// What the client has been told of being the active one once it reads `drained`, starting from
/// `told`.
fn last_focus(told: bool, drained: &[HostEvent]) -> bool {
    drained
        .iter()
        .rev()
        .find_map(|e| match e {
            HostEvent::Focused(f) => Some(*f),
            _ => None,
        })
        .unwrap_or(told)
}

/// A resize on the queue: one right after another replaces it, so a drag that held the drain up
/// builds one back buffer. A zero size (a minimised window) stays its own event.
fn coalesce_resized(queue: &mut Vec<HostEvent>, width: u32, height: u32) {
    if width > 0 && height > 0 {
        if let Some(HostEvent::Resized {
            width: last_width,
            height: last_height,
        }) = queue.last_mut()
        {
            if *last_width > 0 && *last_height > 0 {
                (*last_width, *last_height) = (width, height);
                return;
            }
        }
    }
    queue.push(HostEvent::Resized { width, height });
}

impl WinitWindow {
    /// The largest window, in the window's units, whose frame fits in `area` of its monitor.
    fn window_size_within(
        &self,
        area: impl Fn(&winit::monitor::MonitorHandle) -> Option<winit::dpi::PhysicalSize<u32>>,
    ) -> Option<(u32, u32)> {
        let window = &self.shared.window;
        let monitor = window
            .current_monitor()
            .or_else(|| window.primary_monitor())?;
        let units = self.shared.units;
        let scale = monitor.scale_factor();
        let (w, h) = units.client_size(area(&monitor)?, scale);
        let outer = units.client_size(window.outer_size(), scale);
        let inner = units.client_size(window.inner_size(), scale);
        Some((
            w.saturating_sub(outer.0.saturating_sub(inner.0)),
            h.saturating_sub(outer.1.saturating_sub(inner.1)),
        ))
    }
}

/// `size` in pixels at display scaling `scale`, which counts from 1 and is believed up to 8.
fn scaled_pixels((width, height): (u32, u32), scale: f64) -> (u32, u32) {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 8.0)
    } else {
        1.0
    };
    let size = winit::dpi::LogicalSize::new(width, height).to_physical::<u32>(scale);
    (size.width, size.height)
}

/// `monitor`'s corner and size in pixels; none once the display is gone, where winit's own `size`
/// panics on Windows.
pub(super) fn monitor_area(
    monitor: &winit::monitor::MonitorHandle,
) -> Option<(
    winit::dpi::PhysicalPosition<i32>,
    winit::dpi::PhysicalSize<u32>,
)> {
    #[cfg(windows)]
    {
        use winit::platform::windows::MonitorHandleExtWindows as _;
        let (left, top, right, bottom) = pyreal_console::monitor_area(monitor.hmonitor())?;
        Some((
            winit::dpi::PhysicalPosition::new(left, top),
            winit::dpi::PhysicalSize::new(right.abs_diff(left), bottom.abs_diff(top)),
        ))
    }
    #[cfg(not(windows))]
    {
        #[expect(clippy::disallowed_methods)]
        let size = monitor.size();
        Some((monitor.position(), size))
    }
}

/// Whether `window`'s display can be read: winit reads its size on the way into full screen, and
/// panics on Windows once it is gone.
fn display_answers(window: &winit::window::Window) -> bool {
    !cfg!(windows)
        || window
            .current_monitor()
            .and_then(|m| monitor_area(&m))
            .is_some()
}

/// `monitor`'s size in pixels, as [`monitor_area`] reads it.
fn whole_size(monitor: &winit::monitor::MonitorHandle) -> Option<winit::dpi::PhysicalSize<u32>> {
    monitor_area(monitor).map(|(_, size)| size)
}

/// The part of `monitor` a window may use, in its pixels, where the window system says.
#[allow(clippy::unnecessary_wraps)]
fn usable_area(monitor: &winit::monitor::MonitorHandle) -> Option<winit::dpi::PhysicalSize<u32>> {
    #[cfg(windows)]
    {
        use winit::platform::windows::MonitorHandleExtWindows as _;
        let r = monitor_work_area(monitor.hmonitor())?;
        let span = |a: i32, b: i32| u32::try_from(b - a).ok().filter(|v| *v > 0);
        Some(winit::dpi::PhysicalSize::new(
            span(r.left, r.right)?,
            span(r.top, r.bottom)?,
        ))
    }
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::MonitorHandleExtMacOS as _;
        let (w, h) = pyreal_console::usable_screen_points(monitor.native_id())?;
        Some(winit::dpi::LogicalSize::new(w, h).to_physical(monitor.scale_factor()))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = monitor;
        None
    }
}

impl WindowHost for WinitWindow {
    /// A window that goes by points draws full screen at a share of the monitor's own pixels.
    fn render_scale(&self) -> Option<u32> {
        (self.shared.units == ClientUnits::Points).then_some(100)
    }

    fn window_size_of(&self, client: (u32, u32)) -> (u32, u32) {
        if self.shared.units == ClientUnits::Points {
            let window = &self.shared.window;
            ClientUnits::Points.client_size(window.inner_size(), window.scale_factor())
        } else {
            client
        }
    }

    /// A window counted in points is already as large as on an ordinary screen.
    fn scaled_for_screen(&self, size: (u32, u32)) -> (u32, u32) {
        if self.shared.units == ClientUnits::Pixels {
            scaled_pixels(size, self.shared.window.scale_factor())
        } else {
            size
        }
    }

    fn has_window(&self) -> bool {
        true
    }

    /// On Windows; the other window systems have not been tried.
    fn offers_popouts(&self) -> bool {
        super::popout::OFFERED
    }

    fn client_origin(&self) -> Option<(i32, i32)> {
        super::popout::client_origin(&self.shared.window).filter(|_| super::popout::OFFERED)
    }

    fn set_popouts(&self, wanted: &[PopoutRequest]) {
        self.shared.popouts.borrow_mut().want(
            wanted,
            &self.shared.window,
            self.shared.pixels_per_unit(),
        );
    }

    fn popouts(&self) -> Vec<PopoutWindow> {
        self.shared
            .popouts
            .borrow()
            .list(&self.shared.window, self.shared.pixels_per_unit())
    }

    fn take_popout_events(&self) -> Vec<(u32, PopoutEvent)> {
        self.shared.popouts.borrow_mut().take_events()
    }

    fn hold_at_login_size(&self, held: bool) {
        if !self.player_sizes {
            return;
        }
        let window = &self.shared.window;
        if self.drags.get() == held {
            self.drags.set(!held);
            window.set_resizable(!held);
            window.set_enabled_buttons(if held {
                winit::window::WindowButtons::CLOSE | winit::window::WindowButtons::MINIMIZE
            } else {
                winit::window::WindowButtons::all()
            });
        }
    }

    fn player_sizes_window(&self) -> bool {
        self.player_sizes
    }

    /// The green button makes a Mac's window full screen with no word to the client, which still
    /// has the window down as windowed. A full screen the client asked for is not its own.
    fn full_screen_of_its_own(&self) -> bool {
        self.shared.window.fullscreen().is_some() && !self.held.full_screen_asked.get()
    }

    fn largest_client_size(&self) -> Option<(u32, u32)> {
        self.window_size_within(whole_size)
    }

    /// The monitor's work area on Windows and its visible frame on a Mac; on Linux, where winit
    /// gives neither, the whole monitor.
    fn usable_window_size(&self) -> Option<(u32, u32)> {
        self.window_size_within(|monitor| usable_area(monitor).or_else(|| whole_size(monitor)))
    }

    /// The window's identity, which the cursor images find the window by ([`cursor_window`]).
    /// On Windows it is the window handle.
    fn raw_handle(&self) -> Option<isize> {
        isize::try_from(u64::from(self.shared.window.id())).ok()
    }

    /// The two raw handles `Gpu::new` turns into a surface, read off a winit window. No `unsafe`
    /// is involved: both are plain values `raw-window-handle` hands back.
    ///
    /// It lives here rather than in `crate::gpu` so that it needs no graphics backend feature.
    /// A window that cannot produce a handle
    /// answers `None`, and `Gpu::new(None, …)` is the offscreen device, which is what the caller
    /// would have made of the error anyway.
    fn render_handles(&self) -> Option<pyreal_client_contract::window::WindowHandles> {
        window_handles(&self.shared.window)
            .map_err(|e| tracing::warn!("{e}"))
            .ok()
    }

    fn client_size(&self) -> (u32, u32) {
        let window = &self.shared.window;
        self.shared
            .units
            .view()
            .client_size(window.inner_size(), window.scale_factor())
    }

    /// The window rectangle is read at creation, while the
    /// window has just been created, so the first presentation change has a top-left to keep, and
    /// re-read by every later presentation change. It is read off the window rather than taken
    /// from `place` because `open_window`'s windowed arm never calls `with_position`: winit puts
    /// a framed window wherever the window manager chooses, and *that* is where the player's
    /// window is.
    fn window_rect(&self) -> Option<Rect> {
        // Full screen by the window system's own button, the window's place is the monitor's, and
        // the place it comes back to is where it was.
        if cfg!(target_os = "macos") && self.full_screen_of_its_own() {
            if let Some(before) = self.before_own_full_screen.get() {
                return Some(before);
            }
        }
        self.placed_rect()
    }

    /// `GetSystemMetrics(SM_CXDLGFRAME / SM_CYCAPTION / SM_CYDLGFRAME)`,
    /// read off the window rather than asked of `user32`: this crate is
    /// `#![forbid(unsafe_code)]` and `GetSystemMetrics` is an `unsafe fn`. A decorated
    /// window's outer size *is* those metrics:
    /// `cx = Width + 2*cxDlgFrame`, `cy = Height + cyCaption + 2*cyDlgFrame`), and
    /// `SM_CXDLGFRAME == SM_CYDLGFRAME` on every Windows this targets. A borderless window has
    /// no frame at all, which is why the caller drops this for a full-screen presentation.
    fn frame_metrics(&self) -> Option<(i32, i32, i32)> {
        let window = &self.shared.window;
        let (outer, inner) = (window.outer_size(), window.inner_size());
        let frame = i32::try_from(outer.width.saturating_sub(inner.width)).unwrap_or(0) / 2;
        let caption =
            i32::try_from(outer.height.saturating_sub(inner.height)).unwrap_or(0) - 2 * frame;
        Some((frame, caption.max(0), frame))
    }

    fn screen_metrics(&self, frame_metrics: (i32, i32, i32)) -> ScreenMetrics {
        let window = &self.shared.window;
        let monitor = window
            .current_monitor()
            .or_else(|| window.primary_monitor());
        monitor_metrics(monitor.as_ref(), frame_metrics)
    }

    fn display_modes(&self) -> Vec<DisplayMode> {
        let window = &self.shared.window;
        let monitor = window
            .current_monitor()
            .or_else(|| window.primary_monitor());
        let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
        let mut modes = adapter_display_modes(monitor.as_ref());
        for mode in &mut modes {
            let size = winit::dpi::PhysicalSize::new(mode.width, mode.height);
            (mode.width, mode.height) = self.shared.units.client_size(size, scale);
        }
        modes
    }

    fn set_title(&self, title: &str) {
        self.shared.window.set_title(title);
    }

    fn set_decorations(&self, decorated: bool) {
        self.shared.window.set_decorations(decorated);
    }

    fn set_topmost(&self, topmost: bool) {
        self.shared.window.set_window_level(if topmost {
            winit::window::WindowLevel::AlwaysOnTop
        } else {
            winit::window::WindowLevel::Normal
        });
    }

    /// [`resize_fixed_window`]: on Wayland a window that is not resizable moves its size limits
    /// with it. Asked in the window's units, answered in [`Self::client_size`]'s, which the back
    /// buffer follows.
    fn request_inner_size(&self, width: u32, height: u32) -> (u32, u32) {
        let applied = resize_fixed_window(
            &self.counted(),
            &self.held,
            (width, height),
            self.pins_size_limits,
        );
        // A window counted in points is drawn at its pixels; a Mac sets the size at once.
        let applied = if self.shared.units.view() == self.shared.units {
            applied
        } else {
            self.client_size()
        };
        tracing::debug!(
            "client size {width}x{height} requested, {}x{} answered (limits held here: {}, \
             scale factor {})",
            applied.0,
            applied.1,
            self.pins_size_limits,
            self.shared.window.scale_factor()
        );
        applied
    }

    fn set_outer_position(&self, x: i32, y: i32) {
        self.shared
            .window
            .set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
    }

    fn bring_to_front(&self) {
        let w = &self.shared.window;
        w.set_minimized(false);
        w.set_visible(true);
        w.focus_window();
    }

    /// A monitor holds the window's title bar: a point a little in from its top left.
    fn shows_at(&self, x: i32, y: i32) -> bool {
        let screens: Vec<(i32, i32, u32, u32)> = self
            .shared
            .window
            .available_monitors()
            .filter_map(|m| monitor_area(&m))
            .map(|(p, s)| (p.x, p.y, s.width, s.height))
            .collect();
        shown_on(&screens, x, y)
    }

    fn enter_full_screen_of_its_own(&self) {
        if !display_answers(&self.shared.window) {
            return;
        }
        self.before_own_full_screen.set(self.placed_rect());
        self.entering_own_full_screen
            .set(Some(std::time::Instant::now()));
        self.shared
            .window
            .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
    }

    /// Points on a Mac, pixels elsewhere: see [`kept_from_physical`].
    fn kept_position(&self, at: (i32, i32)) -> (i32, i32) {
        kept_from_physical(
            at,
            self.shared.window.scale_factor(),
            cfg!(target_os = "macos"),
        )
    }

    fn restore_position(&self, at: (i32, i32)) -> bool {
        let points = cfg!(target_os = "macos");
        let screens: Vec<(i32, i32, u32, u32)> = self
            .shared
            .window
            .available_monitors()
            .filter_map(|m| {
                let (p, s) = monitor_area(&m)?;
                let (at, size) = ((p.x, p.y), (s.width, s.height));
                Some(screen_in_kept_units(at, size, m.scale_factor(), points))
            })
            .collect();
        if !shown_on(&screens, at.0, at.1) {
            return false;
        }
        self.shared
            .window
            .set_outer_position(kept_to_position(at, points));
        true
    }

    /// [`set_fixed_window_full_screen`]: on Wayland the size limits are released on the way in,
    /// and a window that is not full screen is not asked to leave it.
    fn set_borderless_fullscreen(&self, full_screen: bool) {
        set_fixed_window_full_screen(
            &self.counted(),
            &self.held,
            full_screen,
            self.pins_size_limits,
        );
    }

    /// A desktop window is made full screen by the window system's own request; a Mac's by its
    /// own green button alone, so there the client offers no switch.
    fn offers_full_screen(&self) -> bool {
        !cfg!(target_os = "macos")
    }

    /// Drain the event queue completely.
    ///
    /// "the pump drains the queue completely each frame — it is not the classic `PeekMessage`-or-
    /// render alternation", which is what a zero timeout on `pump_app_events` gives.
    fn pump_events(&mut self, requested: (u32, u32), full_screen: bool) -> PumpedEvents {
        use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};

        // A window no splash showed is shown by the first frame.
        self.show();
        self.shared.popouts.borrow_mut().show_made();
        let mut queue = self.events.borrow_mut();
        // A window the player sizes keeps the pixels it was dragged to, not the last asked for,
        // and a maximised one the window system's size.
        let window = &self.shared.window;
        let dragged = window.inner_size();
        let presentation = (
            match (self.shared.units, self.player_sizes) {
                (ClientUnits::Pixels, true) if window.is_maximized() => None,
                (ClientUnits::Pixels, true) if dragged.width > 0 && dragged.height > 0 => {
                    Some(dragged)
                }
                (ClientUnits::Pixels, _) => {
                    Some(winit::dpi::PhysicalSize::new(requested.0, requested.1))
                }
                _ => None,
            },
            full_screen,
        );
        self.presentation.set(presentation);
        // A slowed or Low-Power frame's wait has just drained, and on a Mac each run of the loop
        // costs a few milliseconds of AppKit's own.
        let exited = match self.drained_by_wait.take() {
            Some(exited) => exited,
            None => {
                let mut drain = Drain {
                    shared: &self.shared,
                    held: &self.held,
                    pins_size_limits: self.pins_size_limits,
                    presentation,
                    queue: &mut queue,
                    preferences_file: &self.preferences_file,
                    waits: false,
                };
                let status = self
                    .shared
                    .event_loop
                    .borrow_mut()
                    .pump_app_events(Some(std::time::Duration::ZERO), &mut drain);
                matches!(status, PumpStatus::Exit(_))
            }
        };
        self.follow_focus(&mut queue, true);
        if cfg!(target_os = "macos") {
            let full = self.shared.window.fullscreen().is_some();
            let entering = self.entering_own_full_screen.get().map(|t| t.elapsed());
            if full || entering.is_some_and(|_| keeps_windowed_place(false, entering)) {
                self.entering_own_full_screen.set(None);
            }
            if keeps_windowed_place(full, entering) {
                self.before_own_full_screen.set(self.placed_rect());
            }
        }
        // A new render scale or interface changes what the client draws at with no word from the
        // window system.
        let view = self.shared.units.view();
        if self.view.replace(view) != view {
            let (width, height) = self.client_size();
            coalesce_resized(&mut queue, width, height);
        }
        // A held pointer that moved during the drain is put back, as the final client put it
        // back once a frame under mouse look.
        self.shared.put_pointer_back();
        self.shared.keep_pointer_on_screen();
        // PumpStatus::Exit is winit's WM_QUIT. "WM_QUIT stops the drain but does not by itself
        // set the done flag" -- but by the time winit reports Exit its window is gone, so the only
        // honest response is to end the loop.
        PumpedEvents {
            events: Vec::new(),
            exited,
        }
    }

    /// The window shown (the splash is drawn on it next), and its messages let through onto the
    /// queue the first frame drains, routed as every frame's are. A close asked for now is
    /// carried out by that frame.
    fn keep_responding(&self) -> (u32, u32) {
        use winit::platform::pump_events::EventLoopExtPumpEvents;

        self.show();
        let mut queue = self.events.borrow_mut();
        let mut drain = Drain {
            shared: &self.shared,
            held: &self.held,
            pins_size_limits: self.pins_size_limits,
            presentation: (
                (self.shared.units == ClientUnits::Pixels).then(|| self.shared.window.inner_size()),
                false,
            ),
            queue: &mut queue,
            preferences_file: &self.preferences_file,
            waits: false,
        };
        let _ = self
            .shared
            .event_loop
            .borrow_mut()
            .pump_app_events(Some(std::time::Duration::ZERO), &mut drain);
        self.follow_focus(&mut queue, false);
        drop(queue);
        self.client_size()
    }

    /// The window system's messages waited for, up to `timeout`, and routed onto the queue the
    /// next frame drains, as every frame's are.
    fn wait_for_focus(&self, timeout: std::time::Duration) -> bool {
        use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};

        let mut queue = self.events.borrow_mut();
        let before = queue.len();
        let popped = self.shared.popouts.borrow().waiting().len();
        let mut drain = Drain {
            shared: &self.shared,
            held: &self.held,
            pins_size_limits: self.pins_size_limits,
            presentation: self.presentation.get(),
            queue: &mut queue,
            preferences_file: &self.preferences_file,
            waits: true,
        };
        let status = self
            .shared
            .event_loop
            .borrow_mut()
            .pump_app_events(Some(timeout), &mut drain);
        let exited = matches!(status, PumpStatus::Exit(_));
        self.drained_by_wait.waited(exited);
        self.follow_focus(&mut queue, false);
        wakes_a_slowed_frame(queue.get(before..).unwrap_or_default())
            || self
                .shared
                .popouts
                .borrow()
                .waiting()
                .get(popped..)
                .is_some_and(popout_wakes)
    }

    /// The wait of a Low-Power frame: the window's messages as [`Self::wait_for_focus`] takes
    /// them, or the packet watch's wake.
    fn wait_for_wake(
        &self,
        timeout: std::time::Duration,
    ) -> Option<pyreal_client_runtime::low_power::Woken> {
        use pyreal_client_runtime::low_power::Woken;
        let window = self.wait_for_focus(timeout);
        let packet = self.shared.packet_woke.take();
        if window {
            Some(Woken::Window)
        } else {
            packet.then_some(Woken::Packet)
        }
    }

    /// A proxy of the event loop, which another thread wakes the loop through.
    fn packet_waker(&self) -> Option<pyreal_client_runtime::platform::window::PacketWaker> {
        let proxy = self.shared.event_loop.borrow().create_proxy();
        Some(Box::new(move || {
            let _ = proxy.send_event(());
        }))
    }
}

/// Whether a wait drained the window system's messages since the last frame's drain, so the frame
/// takes them without running the loop again, and whether the loop exited then.
#[derive(Debug, Default)]
struct DrainedByWait(std::cell::Cell<Option<bool>>);

impl DrainedByWait {
    /// A wait ran the loop, which `exited` or not.
    fn waited(&self, exited: bool) {
        self.0.set(Some(exited || self.0.get() == Some(true)));
    }

    /// The frame's drain: `None` when it runs the loop itself, otherwise whether the loop exited
    /// during the waits.
    fn take(&self) -> Option<bool> {
        self.0.take()
    }
}

/// Whether a popped-out window's `events` end a background frame's wait: a button or the wheel
/// reached it, or it was asked to close.
fn popout_wakes(events: &[(u32, PopoutEvent)]) -> bool {
    events.iter().any(|(_, e)| {
        matches!(
            e,
            PopoutEvent::CloseRequested
                | PopoutEvent::Refused
                | PopoutEvent::Button { pressed: true, .. }
                | PopoutEvent::Wheel { .. }
        )
    })
}

/// Whether `events` end a background frame's wait: the window took the focus, or a key, button
/// or wheel reached it.
fn wakes_a_slowed_frame(events: &[HostEvent]) -> bool {
    events.iter().any(|e| {
        matches!(
            e,
            HostEvent::Focused(true)
                | HostEvent::KeyboardInput { pressed: true, .. }
                | HostEvent::MouseInput { pressed: true, .. }
                | HostEvent::MouseWheel { .. }
        )
    })
}

/// The two raw handles `Gpu::new` turns into a surface, read off a winit window. No `unsafe`
/// is involved: both are plain values `raw-window-handle` hands back.
///
/// It lives here rather than in `crate::gpu` so that it needs no graphics backend feature.
///
/// # Errors
/// The backend's reason when the window cannot produce a handle (winit's `HandleError`).
pub fn window_handles(
    window: &winit::window::Window,
) -> Result<pyreal_client_contract::window::WindowHandles, String> {
    use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    let display = window
        .display_handle()
        .map_err(|e| format!("display handle: {e}"))?
        .as_raw();
    let window = window
        .window_handle()
        .map_err(|e| format!("window handle: {e}"))?
        .as_raw();
    Ok(pyreal_client_contract::window::WindowHandles { display, window })
}

/// On a Mac, Command is the client's Control: every shortcut, in every interface, takes it. The
/// physical Control key stays Control, for what the system keeps for itself (Command-Tab).
mod command_key {
    use pyreal_input::host::HostEvent;
    use std::cell::Cell;
    use winit::keyboard::KeyCode as K;

    thread_local! {
        /// The left and the right Command key, while held.
        static HELD: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    }

    /// `key` as the client takes it, noting a Command key going down or up.
    pub(super) fn as_control(key: K, pressed: bool) -> K {
        as_control_on(cfg!(target_os = "macos"), key, pressed)
    }

    /// [`as_control`] with the platform said outright.
    fn as_control_on(on_a_mac: bool, key: K, pressed: bool) -> K {
        if !on_a_mac {
            return key;
        }
        let (left, right) = HELD.get();
        match key {
            K::SuperLeft => {
                HELD.set((pressed, right));
                K::ControlLeft
            }
            K::SuperRight => {
                HELD.set((left, pressed));
                K::ControlRight
            }
            other => other,
        }
    }

    /// Whether a Command key is held.
    #[cfg(not(target_os = "android"))]
    pub(super) fn held() -> bool {
        let (left, right) = HELD.get();
        left || right
    }

    /// Command let go of out of the window's sight (Command-Tab away): the modifiers or the focus
    /// loss say so though no key does, so the key's release is queued here.
    pub(super) fn let_go(event: &winit::event::WindowEvent, queue: &mut Vec<HostEvent>) {
        use winit::event::WindowEvent;
        let lifted = match event {
            WindowEvent::ModifiersChanged(mods) => !mods
                .state()
                .contains(winit::keyboard::ModifiersState::SUPER),
            WindowEvent::Focused(false) => true,
            _ => false,
        };
        if lifted {
            released(queue);
        }
    }

    /// The release of each Command key held.
    fn released(queue: &mut Vec<HostEvent>) {
        let (left, right) = HELD.replace((false, false));
        for (held, key) in [(left, K::ControlLeft), (right, K::ControlRight)] {
            if held {
                queue.extend(
                    super::key_from_key_code(key).map(|key| HostEvent::KeyboardInput {
                        key,
                        pressed: false,
                        text: None,
                    }),
                );
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn command_is_control_and_a_release_out_of_sight_is_queued_once() {
            let mac = |key, pressed| as_control_on(true, key, pressed);
            assert_eq!(mac(K::SuperLeft, true), K::ControlLeft);
            assert_eq!(mac(K::SuperRight, true), K::ControlRight);
            assert_eq!(mac(K::KeyC, true), K::KeyC);
            assert!(held());
            assert_eq!(mac(K::SuperRight, false), K::ControlRight);
            let mut queue = Vec::new();
            released(&mut queue);
            assert!(!held());
            assert!(matches!(
                queue.as_slice(),
                [HostEvent::KeyboardInput {
                    key: pyreal_input::keys::Key::CONTROL_LEFT,
                    pressed: false,
                    ..
                }]
            ));
            released(&mut queue);
            assert_eq!(queue.len(), 1, "nothing is held any more");
            // Off a Mac the key is what it is, and nothing is noted as held.
            assert_eq!(
                as_control_on(false, K::SuperLeft, true),
                K::SuperLeft,
                "off a Mac"
            );
            assert!(!held());
        }
    }
}

/// The keys the client has been told are down, and the releases and presses the window system
/// leaves unsaid: a focus loss lets every held key go, and on a Mac the modifiers it reports
/// are taken as the truth about Control, Shift and Alt.
mod held_keys {
    use pyreal_input::held::{HeldKeys, Modifier, Modifiers};
    use pyreal_input::host::HostEvent;
    use std::cell::RefCell;
    use winit::keyboard::{KeyCode as K, ModifiersState as M};

    thread_local! {
        static HELD: RefCell<HeldKeys> = RefCell::new(HeldKeys::default());
    }

    /// `events` onto `queue`, noting the keys they press and let go of.
    pub(super) fn pass(events: impl IntoIterator<Item = HostEvent>, queue: &mut Vec<HostEvent>) {
        HELD.with_borrow_mut(|held| {
            for e in events {
                held.pass(e, queue);
            }
        });
    }

    /// A Mac's modifiers changing: a modifier let go of or pressed out of the window's sight
    /// becomes the key event the window never sent.
    pub(super) fn modifiers_seen(event: &winit::event::WindowEvent, queue: &mut Vec<HostEvent>) {
        let winit::event::WindowEvent::ModifiersChanged(mods) = event else {
            return;
        };
        if cfg!(target_os = "macos") {
            HELD.with_borrow_mut(|held| reconcile(mods.state(), held, queue));
        }
    }

    /// The releases and presses that bring `held` to `mods`. Only a Mac's window system reports
    /// the modifiers after the key that changed them, so only there is a difference unsaid.
    fn reconcile(mods: M, held: &mut HeldKeys, queue: &mut Vec<HostEvent>) {
        let now = Modifiers {
            // Command is the client's Control.
            control: mods.intersects(M::CONTROL | M::SUPER),
            shift: mods.contains(M::SHIFT),
            alt: mods.contains(M::ALT),
        };
        queue.extend(held.release_lifted(now));
        let unseen = [
            (Modifier::Shift, K::ShiftLeft),
            (Modifier::Alt, K::AltLeft),
            (
                Modifier::Control,
                if mods.contains(M::SUPER) {
                    K::SuperLeft
                } else {
                    K::ControlLeft
                },
            ),
        ];
        for (m, code) in unseen {
            if now.holds(m) && !held.holds(m) {
                let key = super::key_from_key_code(super::command_key::as_control(code, true));
                if let Some(key) = key {
                    let press = HostEvent::KeyboardInput {
                        key,
                        pressed: true,
                        text: None,
                    };
                    held.pass(press, queue);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use pyreal_input::keys::Key;

        fn key(code: K, pressed: bool) -> HostEvent {
            HostEvent::KeyboardInput {
                key: super::super::key_from_key_code(code).unwrap(),
                pressed,
                text: None,
            }
        }

        #[test]
        fn modifiers_let_go_away_are_released_and_ones_pressed_away_are_pressed() {
            let mut held = HeldKeys::default();
            let mut queue = Vec::new();
            for e in [key(K::ControlLeft, true), key(K::ShiftRight, true)] {
                held.pass(e, &mut queue);
            }
            queue.clear();
            // Back with Shift let go of and Alt pressed while away.
            reconcile(M::CONTROL | M::ALT, &mut held, &mut queue);
            assert_eq!(queue, [key(K::ShiftRight, false), key(K::AltLeft, true)]);
            queue.clear();
            // What the window already said changes nothing.
            reconcile(M::CONTROL | M::ALT, &mut held, &mut queue);
            assert!(queue.is_empty());
            reconcile(M::empty(), &mut held, &mut queue);
            assert_eq!(queue, [key(K::ControlLeft, false), key(K::AltLeft, false)]);
            assert!(held.is_empty());
        }

        #[test]
        fn a_focus_loss_with_control_held_releases_it_before_the_focus_goes() {
            let mut queue = Vec::new();
            pass([key(K::ControlLeft, true), key(K::KeyW, true)], &mut queue);
            queue.clear();
            pass([HostEvent::Focused(false)], &mut queue);
            assert_eq!(
                queue,
                [
                    key(K::KeyW, false),
                    HostEvent::KeyboardInput {
                        key: Key::CONTROL_LEFT,
                        pressed: false,
                        text: None,
                    },
                    HostEvent::Focused(false),
                ]
            );
            queue.clear();
            pass([HostEvent::Focused(true)], &mut queue);
            assert_eq!(queue, [HostEvent::Focused(true)], "nothing held on return");
        }
    }
}

/// One `winit` window event as the plain `HostEvent` the client reads, or `None` for an event
/// neither the Win32 message mapping nor `App` consumes.
///
/// This is the only place a windowing type is turned into client data, and it is a projection and
/// nothing more.
pub(super) fn host_event(event: &winit::event::WindowEvent) -> Option<HostEvent> {
    use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
    use winit::keyboard::{ModifiersState, PhysicalKey};
    #[cfg(not(target_os = "android"))]
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;

    Some(match event {
        WindowEvent::CloseRequested => HostEvent::CloseRequested,
        WindowEvent::Destroyed => HostEvent::Destroyed,
        WindowEvent::Focused(gained) => HostEvent::Focused(*gained),
        WindowEvent::Resized(size) => HostEvent::Resized {
            width: size.width,
            height: size.height,
        },
        WindowEvent::ScaleFactorChanged { .. } => HostEvent::ScaleFactorChanged,
        WindowEvent::ModifiersChanged(mods) => HostEvent::ModifiersChanged {
            alt: mods.state().contains(ModifiersState::ALT),
        },
        WindowEvent::KeyboardInput { event, .. } => {
            // The tablet's Back closes what is open, as Escape does.
            #[cfg(target_os = "android")]
            if event.logical_key
                == winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack)
            {
                return Some(HostEvent::KeyboardInput {
                    key: pyreal_input::keys::Key::ESCAPE,
                    pressed: event.state == ElementState::Pressed,
                    text: None,
                });
            }
            let PhysicalKey::Code(code) = event.physical_key else {
                return None;
            };
            HostEvent::KeyboardInput {
                key: key_from_key_code(command_key::as_control(
                    code,
                    event.state == ElementState::Pressed,
                ))?,
                pressed: event.state == ElementState::Pressed,
                // `KeyEvent::text` intentionally removes Control before it translates the key.
                // That is useful for shortcut lookup and wrong for `TranslateMessage`, so the
                // supplement is what is carried; see `pyreal_input::pump::key_text_messages`.
                // Command types nothing: its text is the bare letter, which a paste would keep.
                // Android: winit has no modifier supplement there; the key's own text.
                #[cfg(not(target_os = "android"))]
                text: event
                    .text_with_all_modifiers()
                    .filter(|_| !command_key::held())
                    .map(str::to_owned),
                #[cfg(target_os = "android")]
                text: event.text.as_ref().map(|t| t.to_string()),
            }
        }
        WindowEvent::CursorMoved { position, .. } => HostEvent::CursorMoved {
            x: position.x,
            y: position.y,
        },
        // Only the tablet's: elsewhere a finger is the mouse as the system makes it one.
        #[cfg(target_os = "android")]
        WindowEvent::Touch(t) => HostEvent::Touch {
            id: t.id,
            phase: match t.phase {
                winit::event::TouchPhase::Started => pyreal_input::host::TouchPhase::Started,
                winit::event::TouchPhase::Moved => pyreal_input::host::TouchPhase::Moved,
                winit::event::TouchPhase::Ended => pyreal_input::host::TouchPhase::Ended,
                winit::event::TouchPhase::Cancelled => pyreal_input::host::TouchPhase::Cancelled,
            },
            x: t.location.x,
            y: t.location.y,
        },
        WindowEvent::CursorLeft { .. } => HostEvent::CursorLeft,
        WindowEvent::MouseInput { state, button, .. } => HostEvent::MouseInput {
            button: mouse_button(*button),
            pressed: *state == ElementState::Pressed,
        },
        WindowEvent::MouseWheel { delta, .. } => {
            // WHEEL_DELTA is 120 and rides in the high word of WPARAM.
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => {
                    #[allow(clippy::cast_possible_truncation)]
                    // LINT-OK: a scroll distance, not an engine computation; the client only
                    // ever reads the sign and the 120-unit magnitude.
                    {
                        (p.y / 120.0) as f32
                    }
                }
            };
            HostEvent::MouseWheel { notches }
        }
        _ => return None,
    })
}

/// The host's physical key as the `MSG` names it: `wParam`'s virtual key and `lParam`'s scan code.
///
/// `None` for a key the platform has no scan code for or that `winuser.h` has no `VK_*` for: that
/// cannot produce a control specification, so it is not a message the input pipeline could read.
#[must_use]
pub fn key_from_key_code(code: winit::keyboard::KeyCode) -> Option<Key> {
    Some(Key::new(
        crate::pump::vk_from_key_code(code)?,
        crate::pump::scan_code_from_key_code(code)?,
    ))
}

/// Translate the window library's physical identity to the shared key vocabulary.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn input_key_code(code: winit::keyboard::KeyCode) -> pyreal_input::keys::KeyCode {
    use pyreal_input::keys::KeyCode as K;
    use winit::keyboard::KeyCode as W;
    match code {
        W::AltLeft => K::AltLeft,
        W::AltRight => K::AltRight,
        W::ArrowDown => K::ArrowDown,
        W::ArrowLeft => K::ArrowLeft,
        W::ArrowRight => K::ArrowRight,
        W::ArrowUp => K::ArrowUp,
        W::AudioVolumeDown => K::AudioVolumeDown,
        W::AudioVolumeMute => K::AudioVolumeMute,
        W::AudioVolumeUp => K::AudioVolumeUp,
        W::Backquote => K::Backquote,
        W::Backslash => K::Backslash,
        W::Backspace => K::Backspace,
        W::BracketLeft => K::BracketLeft,
        W::BracketRight => K::BracketRight,
        W::BrowserBack => K::BrowserBack,
        W::BrowserFavorites => K::BrowserFavorites,
        W::BrowserForward => K::BrowserForward,
        W::BrowserHome => K::BrowserHome,
        W::BrowserRefresh => K::BrowserRefresh,
        W::BrowserSearch => K::BrowserSearch,
        W::BrowserStop => K::BrowserStop,
        W::CapsLock => K::CapsLock,
        W::Comma => K::Comma,
        W::ContextMenu => K::ContextMenu,
        W::ControlLeft => K::ControlLeft,
        W::ControlRight => K::ControlRight,
        W::Convert => K::Convert,
        W::Delete => K::Delete,
        W::Digit0 => K::Digit0,
        W::Digit1 => K::Digit1,
        W::Digit2 => K::Digit2,
        W::Digit3 => K::Digit3,
        W::Digit4 => K::Digit4,
        W::Digit5 => K::Digit5,
        W::Digit6 => K::Digit6,
        W::Digit7 => K::Digit7,
        W::Digit8 => K::Digit8,
        W::Digit9 => K::Digit9,
        W::End => K::End,
        W::Enter => K::Enter,
        W::Equal => K::Equal,
        W::Escape => K::Escape,
        W::F1 => K::F1,
        W::F10 => K::F10,
        W::F11 => K::F11,
        W::F12 => K::F12,
        W::F13 => K::F13,
        W::F14 => K::F14,
        W::F15 => K::F15,
        W::F16 => K::F16,
        W::F17 => K::F17,
        W::F18 => K::F18,
        W::F19 => K::F19,
        W::F2 => K::F2,
        W::F20 => K::F20,
        W::F21 => K::F21,
        W::F22 => K::F22,
        W::F23 => K::F23,
        W::F24 => K::F24,
        W::F3 => K::F3,
        W::F4 => K::F4,
        W::F5 => K::F5,
        W::F6 => K::F6,
        W::F7 => K::F7,
        W::F8 => K::F8,
        W::F9 => K::F9,
        W::Home => K::Home,
        W::Insert => K::Insert,
        W::IntlBackslash => K::IntlBackslash,
        W::IntlRo => K::IntlRo,
        W::IntlYen => K::IntlYen,
        W::KanaMode => K::KanaMode,
        W::KeyA => K::KeyA,
        W::KeyB => K::KeyB,
        W::KeyC => K::KeyC,
        W::KeyD => K::KeyD,
        W::KeyE => K::KeyE,
        W::KeyF => K::KeyF,
        W::KeyG => K::KeyG,
        W::KeyH => K::KeyH,
        W::KeyI => K::KeyI,
        W::KeyJ => K::KeyJ,
        W::KeyK => K::KeyK,
        W::KeyL => K::KeyL,
        W::KeyM => K::KeyM,
        W::KeyN => K::KeyN,
        W::KeyO => K::KeyO,
        W::KeyP => K::KeyP,
        W::KeyQ => K::KeyQ,
        W::KeyR => K::KeyR,
        W::KeyS => K::KeyS,
        W::KeyT => K::KeyT,
        W::KeyU => K::KeyU,
        W::KeyV => K::KeyV,
        W::KeyW => K::KeyW,
        W::KeyX => K::KeyX,
        W::KeyY => K::KeyY,
        W::KeyZ => K::KeyZ,
        W::Lang1 => K::Lang1,
        W::Lang2 => K::Lang2,
        W::LaunchApp1 => K::LaunchApp1,
        W::LaunchApp2 => K::LaunchApp2,
        W::LaunchMail => K::LaunchMail,
        W::MediaPlayPause => K::MediaPlayPause,
        W::MediaSelect => K::MediaSelect,
        W::MediaStop => K::MediaStop,
        W::MediaTrackNext => K::MediaTrackNext,
        W::MediaTrackPrevious => K::MediaTrackPrevious,
        W::Minus => K::Minus,
        W::NonConvert => K::NonConvert,
        W::NumLock => K::NumLock,
        W::Numpad0 => K::Numpad0,
        W::Numpad1 => K::Numpad1,
        W::Numpad2 => K::Numpad2,
        W::Numpad3 => K::Numpad3,
        W::Numpad4 => K::Numpad4,
        W::Numpad5 => K::Numpad5,
        W::Numpad6 => K::Numpad6,
        W::Numpad7 => K::Numpad7,
        W::Numpad8 => K::Numpad8,
        W::Numpad9 => K::Numpad9,
        W::NumpadAdd => K::NumpadAdd,
        W::NumpadComma => K::NumpadComma,
        W::NumpadDecimal => K::NumpadDecimal,
        W::NumpadDivide => K::NumpadDivide,
        W::NumpadEnter => K::NumpadEnter,
        W::NumpadEqual => K::NumpadEqual,
        W::NumpadMultiply => K::NumpadMultiply,
        W::NumpadSubtract => K::NumpadSubtract,
        W::PageDown => K::PageDown,
        W::PageUp => K::PageUp,
        W::Pause => K::Pause,
        W::Period => K::Period,
        W::Power => K::Power,
        W::PrintScreen => K::PrintScreen,
        W::Quote => K::Quote,
        W::ScrollLock => K::ScrollLock,
        W::Semicolon => K::Semicolon,
        W::ShiftLeft => K::ShiftLeft,
        W::ShiftRight => K::ShiftRight,
        W::Slash => K::Slash,
        W::Space => K::Space,
        W::SuperLeft => K::SuperLeft,
        W::SuperRight => K::SuperRight,
        W::Tab => K::Tab,
        _ => K::Unidentified,
    }
}

/// The host's mouse button as the `0x201`–`0x20D` block names it.
#[must_use]
pub fn mouse_button(button: winit::event::MouseButton) -> MouseButton {
    match button {
        winit::event::MouseButton::Left => MouseButton::Left,
        winit::event::MouseButton::Right => MouseButton::Right,
        winit::event::MouseButton::Middle => MouseButton::Middle,
        winit::event::MouseButton::Back => MouseButton::Back,
        winit::event::MouseButton::Forward => MouseButton::Forward,
        winit::event::MouseButton::Other(n) => MouseButton::Other(n),
    }
}

/// The host caret interval, including the disabled-blink sentinel conversion.
#[must_use]
pub fn caret_blink_time_seconds() -> f64 {
    pyreal_client_contract::window_proc::caret_blink_time_seconds_from_millis(
        pyreal_console::caret_blink_millis(),
    )
}

/// The usable rectangle of a native monitor, when its handle is valid.
#[must_use]
pub fn monitor_work_area(handle: isize) -> Option<pyreal_client_contract::window_proc::Rect> {
    let (left, top, right, bottom) = pyreal_console::monitor_work_area(handle)?;
    Some(pyreal_client_contract::window_proc::Rect {
        left,
        top,
        right,
        bottom,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const MONITOR: (u32, u32) = (2560, 1440);

    /// A fixed-size window under a Wayland compositor that behaves as KWin does, and the backend
    /// in front of it as winit's does.
    ///
    /// * The window's size and size limits reach the compositor with the next commit (a frame).
    /// * The compositor keeps its own record of the window's size. A commit replaces the record
    ///   with the committed size, unless a configure is scheduled, in which case the commit's size
    ///   is disregarded. A record outside the limits schedules a configure back within them.
    /// * A request to leave full screen schedules a configure whatever the window's state; one
    ///   that does leave full screen carries the windowed size the compositor saved on the way in.
    /// * The backend applies a configure's size as it arrives, and that is a resize. A size
    ///   request while the window is configured full screen is not applied.
    struct Compositor {
        /// The limits the next commit carries, when they changed.
        pending_limits: Cell<Option<Option<(u32, u32)>>>,
        limits: Cell<Option<(u32, u32)>>,
        /// The compositor's record of the window's size.
        record: Cell<(u32, u32)>,
        /// The backend's size for the window, which the next commit carries.
        client: Cell<(u32, u32)>,
        /// Whether the last configure was full screen.
        client_full_screen: Cell<bool>,
        full_screen: Cell<bool>,
        restore: Cell<(u32, u32)>,
        /// The size of the scheduled configure.
        scheduled: Cell<Option<(u32, u32)>>,
        /// A size the compositor configures the window to after every commit of another size.
        insists_on: Cell<Option<(u32, u32)>>,
        leave_requests: Cell<u32>,
        size_requests: Cell<u32>,
    }

    impl Compositor {
        /// A window created not resizable: both limits hold its first size.
        fn fixed(size: (u32, u32)) -> Self {
            Self {
                pending_limits: Cell::new(None),
                limits: Cell::new(Some(size)),
                record: Cell::new(size),
                client: Cell::new(size),
                client_full_screen: Cell::new(false),
                full_screen: Cell::new(false),
                restore: Cell::new(size),
                scheduled: Cell::new(None),
                insists_on: Cell::new(None),
                leave_requests: Cell::new(0),
                size_requests: Cell::new(0),
            }
        }

        fn commit(&self) {
            if let Some(limits) = self.pending_limits.take() {
                self.limits.set(limits);
            }
            if self.scheduled.get().is_some() {
                return;
            }
            self.record.set(self.client.get());
            let wanted = self.insists_on.get().or(self.limits.get());
            if let Some(wanted) = wanted.filter(|&w| w != self.record.get()) {
                self.scheduled.set(Some(wanted));
            }
        }

        /// Deliver the scheduled configure; answers the resize it causes.
        fn configure(&self) -> Option<(u32, u32)> {
            let size = self.scheduled.take()?;
            self.client_full_screen.set(self.full_screen.get());
            self.record.set(size);
            (size != self.client.replace(size)).then_some(size)
        }

        /// Run frames until the compositor has nothing more to say, handing each resize to
        /// [`settle_resized`] as the event pump does; answers the resizes the client was given.
        fn settle(&self, held: &HeldSize, pin_limits: bool) -> Vec<(u32, u32)> {
            let mut resizes = Vec::new();
            for _ in 0..8 {
                self.commit();
                let Some(size) = self.configure() else {
                    break;
                };
                resizes.push(settle_resized(self, held, size, pin_limits));
            }
            resizes
        }

        /// The windowed size the compositor and the backend agree on.
        fn agreed(&self) -> (u32, u32) {
            assert_eq!(
                self.record.get(),
                self.client.get(),
                "compositor and backend"
            );
            self.record.get()
        }
    }

    impl FixedSizeWindow for Compositor {
        fn set_size_limits(&self, size: Option<(u32, u32)>) {
            self.pending_limits.set(Some(size));
        }

        fn request_client_size(&self, size: (u32, u32)) -> (u32, u32) {
            self.size_requests.set(self.size_requests.get() + 1);
            if !self.client_full_screen.get() {
                self.client.set(size);
            }
            self.client.get()
        }

        fn is_full_screen(&self) -> bool {
            self.client_full_screen.get()
        }

        fn set_full_screen(&self, full_screen: bool) {
            if full_screen {
                if !self.full_screen.replace(true) {
                    self.restore.set(self.record.get());
                }
                self.scheduled.set(Some(MONITOR));
                return;
            }
            self.leave_requests.set(self.leave_requests.get() + 1);
            let size = if self.full_screen.replace(false) {
                self.restore.get()
            } else {
                self.record.get()
            };
            self.scheduled.set(Some(size));
        }
    }

    /// A windowed presentation change, in the order the runtime makes it: leave full screen, then
    /// ask for the size.
    fn present_windowed(
        window: &Compositor,
        held: &HeldSize,
        size: (u32, u32),
        pin_limits: bool,
    ) -> (u32, u32) {
        set_fixed_window_full_screen(window, held, false, pin_limits);
        resize_fixed_window(window, held, size, pin_limits)
    }

    /// The title bar's and the taskbar's icons are asked for at the display's scale, so Windows
    /// is handed the frame it draws rather than one it has to enlarge.
    #[test]
    fn the_window_icons_are_asked_for_at_the_displays_scale() {
        assert_eq!(icon_sizes(1.0), (16, 32));
        assert_eq!(icon_sizes(1.25), (20, 40));
        assert_eq!(icon_sizes(1.5), (24, 48));
        assert_eq!(icon_sizes(1.75), (28, 56));
        assert_eq!(icon_sizes(2.0), (32, 64));
        assert_eq!(icon_sizes(0.0), (16, 32), "never below the 100% pair");
        assert_eq!(icon_sizes(f64::NAN), (16, 32));
    }

    /// A tool's window (the editor's) is resized and maximised freely; the game's keeps the size
    /// its resolution names.
    #[test]
    fn a_tools_window_can_be_resized_and_maximised_and_the_games_cannot() {
        use winit::window::WindowButtons;
        let cfg = pyreal_client_runtime::config::Config::default();
        let look = |resizable| WindowLook {
            title: "",
            icon_png: &[],
            splash_png: None,
            app_id: "",
            resizable,
            login_size: None,
            in_points: false,
        };
        let game = window_attributes(&cfg, &look(false), None);
        let tool = window_attributes(&cfg, &look(true), None);
        assert!(!game.resizable && tool.resizable);
        assert!(!game.enabled_buttons.contains(WindowButtons::MAXIMIZE));
        assert!(tool.enabled_buttons.contains(WindowButtons::MAXIMIZE));
    }

    /// A game window the player drags stops at the login size; one they cannot drag has no floor.
    #[test]
    fn a_dragged_game_window_stops_at_the_login_size() {
        let cfg = pyreal_client_runtime::config::Config::default();
        let look = |resizable| WindowLook {
            title: "",
            icon_png: &[],
            splash_png: None,
            app_id: "",
            resizable,
            login_size: Some((800, 600)),
            in_points: false,
        };
        let floor = window_attributes(&cfg, &look(true), None).min_inner_size;
        assert_eq!(
            floor,
            Some(winit::dpi::Size::Physical(winit::dpi::PhysicalSize::new(
                800, 600
            )))
        );
        assert_eq!(
            window_attributes(&cfg, &look(false), None).min_inner_size,
            None
        );
    }

    /// A window active with no word of it is told once, after whatever the drain brought.
    #[test]
    fn a_window_active_with_no_word_of_it_is_told_once() {
        use HostEvent::Focused;
        assert_eq!(focus_to_tell(false, &[], true), (true, Some(true)));
        assert_eq!(focus_to_tell(true, &[], true), (true, None));
        assert_eq!(focus_to_tell(false, &[Focused(true)], true), (true, None));
        assert_eq!(
            focus_to_tell(true, &[Focused(true), Focused(false)], true),
            (true, Some(true))
        );
        assert_eq!(focus_to_tell(true, &[Focused(false)], false), (false, None));
    }

    /// The frame after a slowed or Low-Power wait takes what the wait drained.
    #[test]
    fn a_frame_after_a_wait_takes_its_messages_and_keeps_an_exit_seen_in_it() {
        let drained = DrainedByWait::default();
        assert_eq!(drained.take(), None, "a frame with no wait runs the loop");
        drained.waited(false);
        assert_eq!(drained.take(), Some(false));
        assert_eq!(
            drained.take(),
            None,
            "only the frame right after the waits skips it"
        );
        drained.waited(false);
        drained.waited(true);
        drained.waited(false);
        assert_eq!(
            drained.take(),
            Some(true),
            "an exit in any of the waits ends the loop"
        );
    }

    /// A slowed frame's wait ends on the focus coming back or a key, button or wheel, and goes on
    /// through the pointer passing over or the focus going.
    #[test]
    fn a_slowed_frame_wakes_on_the_focus_or_a_press() {
        use pyreal_input::keys::MouseButton;
        assert!(!wakes_a_slowed_frame(&[]));
        assert!(!wakes_a_slowed_frame(&[
            HostEvent::CursorMoved { x: 1.0, y: 2.0 },
            HostEvent::CursorLeft,
            HostEvent::Focused(false),
            HostEvent::MouseInput {
                button: MouseButton::Left,
                pressed: false,
            },
        ]));
        assert!(wakes_a_slowed_frame(&[HostEvent::Focused(true)]));
        assert!(wakes_a_slowed_frame(&[HostEvent::MouseInput {
            button: MouseButton::Left,
            pressed: true,
        }]));
        assert!(wakes_a_slowed_frame(&[HostEvent::MouseWheel {
            notches: 1.0
        }]));
    }

    /// A window counted in pixels that the player sizes, as on Windows, can be resized and
    /// maximised down to the login size, and a size for an ordinary screen grows with the scaling.
    #[test]
    fn a_window_counted_in_pixels_the_player_sizes_can_be_maximised() {
        use winit::dpi::{PhysicalSize, Size};
        let cfg = pyreal_client_runtime::config::Config::default();
        let look = WindowLook {
            title: "",
            icon_png: &[],
            splash_png: None,
            app_id: "",
            resizable: true,
            login_size: Some((800, 600)),
            in_points: false,
        };
        let opened = window_attributes(&cfg, &look, None);
        assert!(opened.resizable);
        assert_eq!(opened.enabled_buttons, winit::window::WindowButtons::all());
        assert_eq!(
            opened.min_inner_size,
            Some(Size::Physical(PhysicalSize::new(800, 600)))
        );
        assert_eq!(scaled_pixels((800, 600), 1.0), (800, 600));
        assert_eq!(scaled_pixels((800, 600), 1.25), (1000, 750));
        assert_eq!(scaled_pixels((800, 600), 1.5), (1200, 900));
        assert_eq!(scaled_pixels((800, 600), 2.0), (1600, 1200));
        assert_eq!(scaled_pixels((800, 600), 0.5), (800, 600));
        assert_eq!(scaled_pixels((800, 600), f64::NAN), (800, 600));
    }

    /// A window counted in points opens as large on a Retina screen as on any other, and the
    /// pointer lands on the same place in the picture; a window counted in pixels is untouched.
    #[test]
    fn a_mac_window_counts_its_size_and_the_pointer_in_points() {
        use winit::dpi::{LogicalSize, PhysicalSize, Size};
        let cfg = pyreal_client_runtime::config::Config::default();
        let look = |in_points| WindowLook {
            title: "",
            icon_png: &[],
            splash_png: None,
            app_id: "",
            resizable: true,
            login_size: Some((800, 600)),
            in_points,
        };
        let opened = window_attributes(&cfg, &look(true), None);
        assert_eq!(
            opened.inner_size,
            Some(Size::Logical(LogicalSize::new(800.0, 600.0)))
        );
        assert_eq!(
            opened.min_inner_size,
            Some(Size::Logical(LogicalSize::new(800.0, 600.0)))
        );

        let points = ClientUnits::Points;
        // Horizon is drawn at the window's own pixels, at the render scale's share of them.
        assert_eq!(points.view_of(false, 50), ClientUnits::Points);
        assert_eq!(points.view_of(true, 100), ClientUnits::Share(100));
        assert_eq!(ClientUnits::Pixels.view_of(true, 50), ClientUnits::Pixels);
        assert_eq!(
            ClientUnits::Share(100).size((800, 600)),
            Size::Logical(LogicalSize::new(800.0, 600.0)),
            "the window is asked for in points whatever it is drawn at"
        );
        let native = PhysicalSize::new(6720, 2836);
        assert_eq!(
            ClientUnits::Share(100).client_size(native, 2.0),
            (6720, 2836)
        );
        assert_eq!(
            ClientUnits::Share(50).client_size(native, 2.0),
            (3360, 1418)
        );
        assert_eq!(
            ClientUnits::Share(50).pointer((1000.0, 500.0), 2.0),
            (500.0, 250.0)
        );
        assert_eq!(
            ClientUnits::Share(50).pixels((500.0, 250.0), 2.0),
            (1000.0, 500.0)
        );
        let retina = 2.0;
        // A window of 1437 by 902 points is 2874 by 1804 of the screen's pixels.
        assert_eq!(
            points.client_size(PhysicalSize::new(2874, 1804), 2.0),
            (1437, 902)
        );
        assert_eq!(
            points.client_size(PhysicalSize::new(1437, 902), 1.0),
            (1437, 902),
            "a screen with one pixel to the point"
        );
        assert_eq!(points.pointer((1000.0, 500.0), retina), (500.0, 250.0));
        assert_eq!(points.pixels((500.0, 250.0), retina), (1000.0, 500.0));
        assert_eq!(
            points.host_event(HostEvent::CursorMoved { x: 10.0, y: 6.0 }, retina),
            HostEvent::CursorMoved { x: 5.0, y: 3.0 }
        );
        assert_eq!(
            points.host_event(HostEvent::CursorLeft, retina),
            HostEvent::CursorLeft
        );

        let pixels = ClientUnits::Pixels;
        assert_eq!(
            pixels.size((800, 600)),
            Size::Physical(PhysicalSize::new(800, 600))
        );
        assert_eq!(
            pixels.client_size(PhysicalSize::new(2874, 1804), retina),
            (2874, 1804)
        );
        assert_eq!(pixels.pointer((1000.0, 500.0), retina), (1000.0, 500.0));
        assert_eq!(pixels.pixels((1000.0, 500.0), retina), (1000.0, 500.0));
    }

    /// Resizes in a row become one, so a drag builds one back buffer; a minimise stays its own.
    #[test]
    fn resizes_in_a_row_become_the_last_and_a_minimise_stays_its_own() {
        let resized = |width, height| HostEvent::Resized { width, height };
        let sizes = |queue: &[HostEvent]| -> Vec<(u32, u32)> {
            queue
                .iter()
                .filter_map(|e| match e {
                    HostEvent::Resized { width, height } => Some((*width, *height)),
                    _ => None,
                })
                .collect()
        };
        let mut queue = vec![resized(900, 700)];
        coalesce_resized(&mut queue, 1000, 800);
        coalesce_resized(&mut queue, 1100, 900);
        assert_eq!(sizes(&queue), [(1100, 900)]);
        coalesce_resized(&mut queue, 0, 0);
        coalesce_resized(&mut queue, 1100, 900);
        assert_eq!(sizes(&queue), [(1100, 900), (0, 0), (1100, 900)]);
    }

    /// In windowed mode, choosing a resolution resizes the window to it and it stays that size.
    #[test]
    fn a_resolution_change_resizes_the_fixed_window_and_the_compositor_keeps_it() {
        let window = Compositor::fixed((800, 600));
        let held = HeldSize::default();
        for size in [(1920, 1080), (800, 600), (1920, 1080), (1024, 768)] {
            assert_eq!(present_windowed(&window, &held, size, true), size);
            assert_eq!(window.settle(&held, true), [], "no resize back");
            assert_eq!(window.agreed(), size);
        }
        assert_eq!(window.leave_requests.get(), 0, "never full screen");
        assert_eq!(window.size_requests.get(), 4, "each size asked for once");
    }

    /// Full screen fills the monitor, and leaving it at a new resolution ends at that resolution:
    /// the compositor restores the old windowed size first, and the size is asked for once more.
    #[test]
    fn leaving_full_screen_at_a_new_resolution_ends_at_that_resolution() {
        let window = Compositor::fixed((800, 600));
        let held = HeldSize::default();
        set_fixed_window_full_screen(&window, &held, true, true);
        assert_eq!(window.settle(&held, true), [MONITOR]);
        assert_eq!(window.agreed(), MONITOR, "not held to the windowed size");

        // Still full screen when asked: the backend answers the monitor's size.
        assert_eq!(present_windowed(&window, &held, (1024, 768), true), MONITOR);
        assert_eq!(window.leave_requests.get(), 1);
        assert_eq!(
            window.settle(&held, true),
            [(1024, 768)],
            "800x600 asked past"
        );
        assert_eq!(window.agreed(), (1024, 768));
        assert_eq!(window.size_requests.get(), 2);
    }

    /// Full screen asked for and left before the compositor answered is still left.
    #[test]
    fn full_screen_asked_for_and_not_yet_answered_is_still_left() {
        let window = Compositor::fixed((800, 600));
        let held = HeldSize::default();
        set_fixed_window_full_screen(&window, &held, true, true);
        present_windowed(&window, &held, (800, 600), true);
        assert_eq!(window.leave_requests.get(), 1);
        window.settle(&held, true);
        assert_eq!(window.agreed(), (800, 600));
    }

    /// A compositor that keeps answering with its own size is believed after the one second ask.
    #[test]
    fn a_compositor_that_insists_on_its_own_size_is_asked_again_only_once() {
        let window = Compositor::fixed((800, 600));
        let held = HeldSize::default();
        window.insists_on.set(Some((1600, 900)));
        present_windowed(&window, &held, (1920, 1080), true);
        assert_eq!(
            window.settle(&held, true),
            [(1920, 1080), (1600, 900)],
            "asked again, then kept"
        );
        assert_eq!(window.agreed(), (1600, 900));
        assert_eq!(window.size_requests.get(), 2);
    }

    /// Elsewhere this module holds no limits, asks to leave full screen on every windowed change
    /// as it always did, and passes a differing resize through without asking again.
    #[test]
    fn a_backend_that_moves_the_limits_itself_is_only_asked_for_the_size() {
        let window = Compositor::fixed((800, 600));
        window.limits.set(None);
        let held = HeldSize::default();
        assert_eq!(
            present_windowed(&window, &held, (1024, 768), false),
            (1024, 768)
        );
        assert_eq!(window.pending_limits.get(), None, "limits untouched");
        assert_eq!(window.leave_requests.get(), 1, "leave asked for");
        assert_eq!(window.settle(&held, false), [(800, 600)], "not asked again");
        assert_eq!(window.size_requests.get(), 1);
        set_fixed_window_full_screen(&window, &held, true, false);
        assert_eq!(window.pending_limits.get(), None, "limits untouched");
    }

    /// A cursor's hotspot is carried into its picture, and one past the 32x32 image is held to
    /// its last row or column.
    #[test]
    fn a_cursor_hotspot_is_carried_and_held_inside_the_picture() {
        assert_eq!(picture_hotspot(0, 32), 0);
        assert_eq!(picture_hotspot(14, 32), 14);
        assert_eq!(picture_hotspot(31, 32), 31);
        assert_eq!(picture_hotspot(32, 32), 31);
        assert_eq!(picture_hotspot(u32::MAX, 32), 31);
    }

    /// While the window holds the pointer by putting it back, its reports of the pointer become
    /// the mouse's movement and its report of the put-back is not reported; a locked pointer
    /// reports nothing of its own; leaving the window is not reported; and the window losing the
    /// focus or being minimised lets go of the pointer and is reported. With nothing held every
    /// event is reported.
    #[test]
    fn a_held_pointer_reports_its_movement_and_not_its_put_back_and_is_let_go_when_the_window_goes_away(
    ) {
        let (put_back, now) = PutBack::new((100.0, 50.0), (400.0, 300.0), true);
        assert_eq!(now, Some((400.0, 300.0)));
        let mut held = Hold::PutBack(put_back);
        assert_eq!(
            held_event(&mut held, Seen::PointerAt((400.0, 300.0))),
            HeldEvent::Swallow,
            "the report of the pointer put in the middle"
        );
        assert_eq!(
            held_event(&mut held, Seen::PointerAt((430.0, 290.0))),
            HeldEvent::Motion((30.0, -10.0))
        );
        assert_eq!(
            held_event(&mut held, Seen::PointerAt((431.0, 290.0))),
            HeldEvent::Motion((1.0, 0.0))
        );
        assert_eq!(held_event(&mut held, Seen::PointerLeft), HeldEvent::Swallow);
        assert_eq!(held_event(&mut held, Seen::Other), HeldEvent::Report);
        assert_eq!(held_event(&mut held, Seen::Away), HeldEvent::LetGo);
        let mut free = Hold::Free;
        assert_eq!(
            held_event(&mut free, Seen::PointerAt((3.0, 4.0))),
            HeldEvent::Report
        );
        assert_eq!(held_event(&mut free, Seen::Away), HeldEvent::Report);
        let mut locked = Hold::Locked;
        assert_eq!(
            held_event(&mut locked, Seen::PointerAt((3.0, 4.0))),
            HeldEvent::Swallow
        );
        assert_eq!(held_event(&mut locked, Seen::Away), HeldEvent::LetGo);
    }

    /// The named keys are what the host table answers.
    #[test]
    fn the_named_keys_are_what_the_host_table_answers() {
        use winit::keyboard::KeyCode as K;
        for (code, named, name) in [
            (K::Escape, Key::ESCAPE, "Escape"),
            (K::Space, Key::SPACE, "Space"),
            (K::KeyC, Key::KEY_C, "KeyC"),
            (K::KeyW, Key::KEY_W, "KeyW"),
            (K::ControlLeft, Key::CONTROL_LEFT, "ControlLeft"),
            (K::ArrowUp, Key::ARROW_UP, "ArrowUp"),
        ] {
            assert_eq!(key_from_key_code(code), Some(named), "{name}");
        }
    }

    /// The keys German, French, Brazilian and Japanese layouts type with, and F13-F24, reach the
    /// game rather than being dropped.
    #[test]
    fn the_keys_other_layouts_type_with_are_not_dropped() {
        use winit::keyboard::KeyCode as K;
        for code in [
            K::IntlBackslash,
            K::IntlRo,
            K::IntlYen,
            K::NumpadComma,
            K::NumpadEqual,
            K::F13,
            K::F24,
        ] {
            assert!(key_from_key_code(code).is_some(), "{code:?}");
        }
    }

    /// Monitor metrics carries the selected monitors real work area.
    #[cfg(windows)]
    #[test]
    fn monitor_metrics_carries_the_selected_monitors_real_work_area() {
        use winit::platform::pump_events::EventLoopExtPumpEvents as _;
        use winit::platform::windows::{
            EventLoopBuilderExtWindows as _, MonitorHandleExtWindows as _,
        };

        /// Reads the primary monitor off the running loop, and makes no window.
        struct Primary(Option<winit::monitor::MonitorHandle>);
        impl winit::application::ApplicationHandler for Primary {
            fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
                self.0 = event_loop.primary_monitor();
            }
            fn window_event(
                &mut self,
                _: &winit::event_loop::ActiveEventLoop,
                _: winit::window::WindowId,
                _: winit::event::WindowEvent,
            ) {
            }
        }

        let mut builder = winit::event_loop::EventLoop::builder();
        builder.with_any_thread(true);
        let mut event_loop = builder.build().expect("read-only event loop");
        let mut primary = Primary(None);
        event_loop.pump_app_events(Some(std::time::Duration::ZERO), &mut primary);
        let monitor = primary.0.expect("primary monitor");
        let expected =
            monitor_work_area(monitor.hmonitor()).expect("the primary monitor has a work area");
        let actual = monitor_metrics(Some(&monitor), (3, 23, 3));

        assert_eq!(actual.work_area, Some(expected));
        assert!(expected.left < expected.right && expected.top < expected.bottom);
        assert!(expected.left >= actual.origin.0 && expected.top >= actual.origin.1);
        assert!(expected.right <= actual.origin.0 + actual.cx_screen);
        assert!(expected.bottom <= actual.origin.1 + actual.cy_screen);
        assert_eq!(monitor_work_area(0), None);
        assert_eq!(monitor_work_area(-1), None);
        assert_eq!(monitor_metrics(None, (3, 23, 3)).work_area, None);

        let (corner, size) = monitor_area(&monitor).expect("the primary monitor has an area");
        #[expect(clippy::disallowed_methods)]
        let told = monitor.size();
        assert_eq!((corner, size), (monitor.position(), told));
    }

    /// The cursor grows with the interface and the display, never below retail's 32 pixels; on
    /// a Mac, whose cursor pixels are points, a Retina display's own doubling is taken out.
    #[test]
    fn the_cursor_is_drawn_at_the_interface_or_display_scale() {
        // 1920 by 1080 at 100%, the interface at 100%.
        assert_eq!(cursor_side(1.0, 1.0, 1.0, false), 32);
        // The same screen set to 125% by the system.
        assert_eq!(cursor_side(1.0, 1.0, 1.25, false), 40);
        // 3840 by 2160 at 150%, the interface at 200%.
        assert_eq!(cursor_side(2.0, 1.0, 1.5, false), 64);
        // A short window shrinks the interface but not the cursor.
        assert_eq!(cursor_side(0.6, 1.0, 1.0, false), 32);
        assert_eq!(cursor_side(3.0, 1.0, 1.0, false), 96);
        assert_eq!(cursor_side(9.0, 1.0, 1.0, false), 192, "held at six times");
        assert_eq!(cursor_side(f32::NAN, 1.0, f64::NAN, false), 32);
        // A Retina Mac: 32 points is 64 pixels already.
        assert_eq!(cursor_side(2.0, 1.0, 2.0, true), 32);
        assert_eq!(cursor_side(1.0, 1.0, 2.0, true), 32);
        assert_eq!(cursor_side(3.0, 1.0, 2.0, true), 48);
        assert_eq!(cursor_side(1.0, 1.0, 1.0, true), 32);
    }

    /// Premultiplied, a pixel's colour is scaled by its alpha; shown and clear pixels keep theirs.
    #[test]
    fn a_cursor_picture_is_premultiplied() {
        let mut rgba = vec![200, 100, 50, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        premultiply(&mut rgba);
        assert_eq!(rgba, [100, 50, 25, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    /// The Cursor Size multiplies the size the interface and display give the cursor.
    #[test]
    fn the_cursor_size_multiplies_the_cursor() {
        // 3840 by 2160 at 100%, the interface at 200%: 64 pixels, and the sizes around it.
        assert_eq!(cursor_side(2.0, 0.75, 1.0, false), 48);
        assert_eq!(cursor_side(2.0, 1.5, 1.0, false), 96);
        assert_eq!(cursor_side(2.0, 3.0, 1.0, false), 192);
        // 1080p at 100%: 75% is smaller than retail's 32.
        assert_eq!(cursor_side(1.0, 0.75, 1.0, false), 24);
        assert_eq!(cursor_side(1.0, 1.25, 1.0, false), 40);
        // A Retina Mac at 200%: 32 points, 64 at 200%.
        assert_eq!(cursor_side(2.0, 2.0, 2.0, true), 64);
        assert_eq!(cursor_side(1.0, 0.75, 2.0, true), 24);
        assert_eq!(cursor_side(1.0, f32::NAN, 1.0, false), 32);
    }

    /// A hotspot moves with the picture it is in, and one past the 32x32 picture is held to its
    /// edge at any size.
    #[test]
    fn a_hotspot_is_drawn_at_the_cursors_size() {
        assert_eq!(picture_hotspot(14, 32), 14);
        assert_eq!(picture_hotspot(14, 64), 28);
        assert_eq!(picture_hotspot(14, 48), 21);
        assert_eq!(picture_hotspot(0, 96), 0);
        assert_eq!(picture_hotspot(40, 32), 31);
        assert_eq!(picture_hotspot(40, 64), 62);
    }
}
