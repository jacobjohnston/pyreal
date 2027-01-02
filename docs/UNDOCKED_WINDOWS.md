# Panels in windows of their own

A window of the interface can be popped out of the game's window into a window of the desktop's,
on this monitor or another, and docked back. Every one is docked until the player pops it out. It
has been built for Windows 11 and tried on macOS, and is offered on those two
([On a Mac](#on-a-mac), [Elsewhere](#elsewhere)).

## Using it

The button on a window's title bar, a box with an arrow, pops it out. A popped-out window keeps the
interface's frame and title bar, has none of the system's, and is moved by dragging the title bar.
The Dock button, a box with an arrow coming in, stands on the title bar where that button was and
puts it back where it stood. While any window is out, an icon with the same
box and arrow stands at the top of the game's window, left of the server line (the HUD element
`popouts`, Popped-Out Windows). A click lists every popped-out window under it, over the rest of the
HUD, closed ones marked as such, each with Bring Back, and Bring All Back under them. Closing it, by the title bar's
button, its key or Alt+F4, does not dock it: opened again, it opens in a window of its own where it
was.

A popped-out window belongs to the game window. It has no button of its own on the taskbar or place
in Alt+Tab, stands in front of the game window, and is minimized and brought back with it.

Every window of the client's can be popped out but the HUD Layout, which arranges the game's
window. RynthAi's dashboard has no title bar: it pops out from the Pop Out chip on its header or
its Options menu, and out, it is moved by its header and its window grows with its drawers and
menus. Plugins' windows, and what is part of the HUD (chat, radar, vitals and the like), stay in the game's
window. A window added to the interface later is poppable: `kept_name` names every
`WindowId`, so the compiler asks for its name.

Allow Window Pop-Outs, under Colour Scheme on the Interface tab (`window-pop-outs`, on by default on Windows and off on macOS,
shown only where the host offers popped-out windows), turns it all off. Off, the client behaves as
on a host that offers none: no title bar button and no icon, the popped-out windows come back, and
the file below is neither read nor written, so turning it on again puts them back where they were.

## Docked unless the player says otherwise

Which windows are out, and where each stood, is kept for each character in
`horizon-popouts-<server>-<character>.txt` beside the other interface files, one line a window:

```text
window	<name>	<out|docked>	<open|shut>	[<x>	<y>]
```

A window is docked on a first run, with settings from before there was this file, when the file or
its line cannot be read, and when the system will not make a window (`PopoutEvent::Refused`) or the
graphics card cannot draw on one. A player who pops nothing out gets no file. Lines a build cannot read are written
back as they were. The file is written at most once a second, and as the interface is let go of.

A host that offers no popped-out windows (every system but Windows, and the headless tests' window
unless it says otherwise) gets no title bar button, and the file is neither read nor written, so
nothing in it is lost.

At login, a window that was left out and open is opened again if it is one the player opens at any
time (the list is `reopens`). One the game opens on something, a corpse or a shop, waits for the
game and then opens in a window of its own. A window goes back to its place while some screen still
holds its title bar, and otherwise opens by the game window. Popped-out windows exist only in the
world; at the character screen they are closed.

## How it stands

| Part | Where |
|---|---|
| The window host's half: opening, closing and listing popped-out windows, and their input | `core/client-contract/src/window.rs`, `core/client-runtime/src/platform/window.rs` (`WindowHost`), `pyreal/desktop/src/platform/popout.rs` and `window.rs` |
| A surface and a picture for each | `pyreal/client/crates/scene/src/popout.rs` |
| Which windows pop out, their input, what they draw and what passes between them | `pyreal/client/crates/horizon/src/ui/panels/popout.rs`, `horizon/src/runtime/popouts.rs` |
| What is kept of them | `pyreal/client/crates/horizon/src/ui/panels/popout/saved.rs` |
| The title bar button | `pyreal/client/crates/ui-kit/src/widgets.rs` |

The interface says each frame which windows it wants and what each shows
(`UiContext::set_popouts`). The presentation hears first, so a window left out has its surface
dropped before the window itself is closed; the host then opens and closes windows to match.

## A second surface on the same device

Each popped-out window has its own `wgpu::Surface` made from the adapter and device the game
already draws with (`Gpu::surface_for`), so the interface's textures, glyph atlas and pipelines
are shared and nothing is uploaded twice. A second picture is composed through the same upload
cache (`Overlay::compose_aside`, which does not count as a frame of its own).

It is drawn after the game window's frame is presented, with the engine's overlay pass into a
target kept for that window (`Overlay::swap_target`): the game window's interface picture, which
its compositor and the portal's presenting thread read, is not touched. Its surface calls do not
take the `presenting` lock: that is for the game window's surface, and the portal thread holds it
nearly all the time portal space is up.

A popped-out window is drawn when its picture changes and once a second besides (ten times a second
while it shows the paper doll), never more than once in 15 ms, and presented without waiting for
its display (Mailbox where offered). It cannot hold the game's frame rate to a second monitor's
refresh. While one is on screen, a hidden game window still draws frames, so the popped-out one
stays live; a minimized game window has taken its popped-out windows with it, and rests. The blurred
ground behind a panel belongs to the game window's picture and is not drawn in a popped-out one.

## Input

Each popped-out window has its own `InputFrame` and `DrawList`. A click, a drag or the wheel there
reaches only its panel, and nothing in it moves the character. What a panel opens on itself, from
tooltips and item details to right-click menus and the rename and split boxes, opens in its window.
In the desktop host its pointer events are queued by popped-out window, apart from the game
window's: a popped-out window's close button must never be read as the game's.

Keys go the other way: a popped-out window's key events take the game window's route, so the game's
bindings work whichever window is active. The interface takes two things for the active popped-out
window: every key while one of its text boxes has the keyboard, and Escape, which closes what is
open on the panel and then the panel.

A question to the player stands in the middle of the game's window, which a popped-out window can lie
over. `Panes::cover` draws the question on each popped-out window over its place, a script's too, and
`Panes::lend` gives the game's window the pointer and the presses made on it there. While a question
is up, Escape answers it, whichever window is active.

An item can be dragged between windows: from a popped-out pack into the world or a slot of the
game's, and back. `Panes::carry` hands the drag to the window it is let go over, by where each
window stands on the desktop. On Windows a popped-out window stands in front of the game's
(`PopoutWindow::in_front`), so what is let go over it is never the world's behind it. Elsewhere the
game's window is on top of the others for a drag that began in it. Of two popped-out windows, the
one last made or used is on top.

The application counts as focused while any of its windows is. Leaving the game window still lets
go of held keys; moving to a popped-out window does not slow the game as an inactive one is.

## Size and DPI

A window opens at the size of the docked window, title bar included,
at the game window's layout scale, and follows when that size changes. The host
reports each window's size in pixels and `pixels_per_unit`: its monitor's
scale over the game window's, so a panel on a 200% monitor beside a 100% game window is drawn twice
as many pixels wide and stands the same size to the eye.

The player resizes a window by its right edge, its bottom edge or the corner between them, if the
panel can be resized docked (`sizes.rs`). A double-click on its title bar or a held edge puts back
the panel's own size. Reset Layout, on Settings' Interface tab, docks and closes all the windows.

## What it does not do

- The yes or no boxes a panel raises (training a skill, forgetting a spell, deleting a journal
  page, abandoning a contract, Reset Layout, Keep, Junk and grouping) and the key layout and key
  capture boxes appear in the game's window.
- A mouse button cannot be bound from a popped-out Settings: that window's pointer does not reach
  the input manager.
- A gamepad does not reach popped-out windows.
- They show the system's pointer, not the game's.
- Asking for a window that is already out (its button on another panel) does not bring it forward.
- Windows reopened at login may take the focus from the game.
- In Low-Power Mode a popped-out window is drawn with the card, once a second. Taking the focus, a
  key, a click, the wheel or a close in it ends the mode, as in the game window.

## On Windows

The game window owns each popped-out one (`owned_by` in `desktop/src/platform/popout.rs`), which
is what keeps them off the taskbar, in front of the game window, a full-screen one included, and
minimized with it. Having no taskbar button to come back from, they have no minimize button.

A popped-out window is made without the system's title bar and border, and with square corners to
fit the interface's frame. Once the title bar the interface draws is pulled more than a few units,
the interface says so (`PopoutRequest::moving`) and the host has the system move the window
(`drag_window`). That runs the system's own loop, and frames stop until it lets go, as they do
while the game window is dragged.

## On a Mac

Offered since it was tried on one Retina screen: popping out, typing, tooltips, drags and moving by
the title bar work there. What differs from Windows:

- **Moving:** the system's move (`drag_window`) starts from the event being handled, and the
  request comes a frame after the press, so it threw windows off the screen. A Mac's popped-out
  window follows the pointer itself while its title bar is held (`MOVES_ITSELF`), from where the
  pointer is on the desktop, until the button is let go or the window loses the focus. Frames go on
  while it moves.
- **Ownership:** there is none. The windows are ordinary ones of the application: not in front of
  the game window when it is clicked, and not minimized with it. Cmd-Tab and the Dock are the
  application's alone, so they get no entries of their own.
- **Presenting:** Metal has no Mailbox, so these windows present without display sync. A covered
  window skips its frame (wgpu-hal's occlusion check) instead of waiting on the display.

Not yet tried, from reading the code:

- **Drags between windows** take `PopoutWindow::origin`, `WindowHost::client_origin` and window
  sizes to be pixels of one desktop. A Mac's screens of different scales share a desktop only in
  points, so a drag between a Retina screen and one of another scale may land in the wrong place.
  Kept places are in points already.
- **Full screen:** the green button puts the game in a Space of its own. A window popped out then
  may open on another Space, or as a tab (`set_allows_automatic_window_tabbing` is not called).
- **Hover:** a Mac tells only the active window of pointer moves, so hover in the others waits for
  a click.
- **Pacing:** with every window covered, the client goes on pacing itself as if one could be seen.

## Elsewhere

Nothing is offered there and the client behaves as it did. Phones and the browser have no windows
to give.

### Linux

X11 is expected to work as written, once offered. Under Wayland a client cannot place its windows
or learn where they are, so places would not be kept and nothing could be dragged between windows;
and a surface is not shown until something is presented to it, so opening hidden and showing after
the first frame does nothing there.
