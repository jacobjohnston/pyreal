//! The plain data a host window contributes: the two raw handles, a `RECT` and the monitor
//! metrics.
//!
//! None of the three is presentation and none is a platform call — they are the *shape* of the
//! answers a window gives, which `pyreal_client_runtime::platform::window::WindowHost` returns and
//! `pyreal_desktop::platform::window::WinitWindow` fills in. They live here rather than in the
//! renderer because that trait is in a core crate, and a core crate may not name a renderer.
//!
//! `pyreal_client_contract::window::WindowHandles` and `pyreal_client_contract::window_proc::{Rect, ScreenMetrics}`
//! are `pub use`s of what is here.

use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
pub use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

/// The two handles a window contributes: enough for `ash-window` to make a surface on any of the
/// three platforms, and enough for `CreateSwapChainForHwnd` on Windows.
#[derive(Debug, Clone, Copy)]
pub struct WindowHandles {
    pub display: RawDisplayHandle,
    pub window: RawWindowHandle,
}

/// A window popped out of the game's own, as the interface asks the window host for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoutRequest {
    /// The interface's own name for it, the same from frame to frame.
    pub id: u32,
    pub title: String,
    /// The size it opens at, in the units the game's window counts its size in.
    pub size: (u32, u32),
    /// Where it opens, as [`PopoutWindow::at`] said it stood; a host with no screen there, or
    /// given none, chooses the place.
    pub at: Option<(i32, i32)>,
    /// The player took hold of the title bar the interface draws in it, in this frame: the
    /// window system is to move the window with the pointer until the button comes up.
    pub moving: bool,
    /// How far the window is to move this frame, right and down, in its own pixels: what it
    /// shows grew or shrank on its left or top, and the rest stays where it stood on the desktop.
    pub shift: (i32, i32),
}

/// A window a drawing surface can be made on and then holds: shared, so the window lasts as long
/// as its surface does, and making the surface needs no promise of the caller's.
pub trait SurfaceWindow:
    HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync
{
}

impl<T: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Send + Sync + ?Sized> SurfaceWindow
    for T
{
}

/// A popped-out window as the window host has it.
#[derive(Debug, Clone)]
pub struct PopoutWindow {
    /// [`PopoutRequest::id`].
    pub id: u32,
    pub handles: WindowHandles,
    /// The window itself, for its drawing surface.
    pub target: Arc<dyn SurfaceWindow>,
    /// Its client size, in pixels: the size its picture is drawn at, and what its pointer is
    /// counted in.
    pub size: (u32, u32),
    /// Its pixels to one unit of the game's window, from the two screens' display scaling: what
    /// the interface's scale is multiplied by in it.
    pub pixels_per_unit: f64,
    /// Whether it is on screen yet. A window is made hidden and shown once it has had a frame to
    /// be drawn in, so its picture is drawn again when this turns true.
    pub shown: bool,
    /// Where it stands, in the units the host keeps places in, to open it there again; `None`
    /// while it is minimised or where the system does not say.
    pub at: Option<(i32, i32)>,
    /// The top-left corner of its client area on the desktop, in pixels, where the system says:
    /// what a drag from one window to another is found by.
    pub origin: Option<(i32, i32)>,
    /// The left and right edges of the screen it stands on, in the same pixels, where the system
    /// says.
    pub screen: Option<(i32, i32)>,
    /// Whether it always stands in front of the game's window, as one that window owns does.
    pub in_front: bool,
}

/// What the player did to a popped-out window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PopoutEvent {
    /// The window system's own way of closing it, such as Alt+F4.
    CloseRequested,
    /// The window system would not make the window.
    Refused,
    /// The pointer moved to this point, in the window's pixels.
    PointerMoved { x: f64, y: f64 },
    /// The pointer left the window.
    PointerLeft,
    /// A mouse button went down or came up: `0` left, `1` right, `2` middle.
    Button { button: u8, pressed: bool },
    /// The wheel, in notches, up positive.
    Wheel { notches: f32 },
    /// The window became the active one: what is typed from now on is typed in it.
    Focused,
    /// The window lost the focus: a button held in it is not going to be let go of in it.
    Unfocused,
}

/// A monitor's rectangle and the frame metrics reads, in the process's
/// own (DPI-unaware, therefore virtual) coordinate space.
///
/// `cx_screen`/`cy_screen` are `GetSystemMetrics(SM_CXSCREEN = 0)` / `(SM_CYSCREEN = 1)`, which
/// describe the **primary** monitor and are the only screen the retail client can see;
/// [`Self::origin`] is this rebuild's one addition, so a borderless window can be put on the
/// monitor the player is actually using. It is `(0, 0)` for the primary monitor, which is where
/// retail always is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenMetrics {
    /// `GetSystemMetrics(SM_CXSCREEN = 0)`.
    pub cx_screen: i32,
    /// `GetSystemMetrics(SM_CYSCREEN = 1)`.
    pub cy_screen: i32,
    /// `GetSystemMetrics(SM_CXDLGFRAME = 7)`.
    pub cx_dlg_frame: i32,
    /// `GetSystemMetrics(SM_CYCAPTION = 4)`.
    pub cy_caption: i32,
    /// `GetSystemMetrics(SM_CYDLGFRAME = 8)`.
    pub cy_dlg_frame: i32,
    /// `SystemParametersInfoA(SPI_GETWORKAREA = 0x30, 16, &rect, 0)`. `None` is the call
    /// **failing**, which the device answers by skipping the whole clamp.
    pub work_area: Option<Rect>,
    /// The monitor's top-left. Retail has no such concept and is always at `(0, 0)`.
    pub origin: (i32, i32),
}

/// A Win32 `RECT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
