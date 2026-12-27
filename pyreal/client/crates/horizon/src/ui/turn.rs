//! A figure in a preview that the player turns by dragging it: the character being made, the
//! character in the Character window and on character select, and the mule in the DreamWeave
//! window.

use crate::draw::Rect;
use crate::ui::kit::Ctx;

/// How far a figure turns for each point the pointer is dragged across it, in degrees.
pub const DEGREES_PER_POINT: f32 = 0.6;
/// What tells the player a figure turns.
pub const HINT: &str = "Drag to turn";
/// How long a figure may go undrawn and still face the way it was turned, in seconds: past it
/// (its window shut, its view left) it faces front again.
const KEPT_SECONDS: f64 = 0.5;

/// How far a figure has been turned from its front, and the drag that turns it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    /// How far it is turned from its front, in degrees.
    pub turned: f32,
    /// Where the pointer was last frame while it is being turned.
    turning: Option<f32>,
    /// Whose figure it is, and when it was last drawn.
    who: u64,
    seen: f64,
}

impl Default for Turn {
    fn default() -> Self {
        Self {
            turned: 0.0,
            turning: None,
            who: 0,
            seen: f64::NEG_INFINITY,
        }
    }
}

impl Turn {
    /// Face front again.
    pub const fn face_front(&mut self) {
        self.turned = 0.0;
        self.turning = None;
    }

    /// The way it faces, in degrees, for a figure whose front is `front`.
    #[must_use]
    pub fn heading(&self, front: f32) -> f32 {
        (front + self.turned).rem_euclid(360.0)
    }

    /// Whether the player is turning it now.
    #[must_use]
    pub const fn turning(&self) -> bool {
        self.turning.is_some()
    }

    /// One frame of the figure `who` drawn over `figure` at interface scale `scale`: a press on
    /// it starts a turn, which goes on while the button is held wherever the pointer goes. A
    /// press while `free` is false is another's (an item is in hand) and turns nothing. Another
    /// figure than last frame's, or one that went undrawn a while, faces front. Whether it is
    /// being turned.
    pub fn step(
        &mut self,
        ctx: &mut Ctx<'_>,
        scale: f32,
        figure: Rect,
        who: u64,
        free: bool,
    ) -> bool {
        if who != self.who || ctx.time - self.seen > KEPT_SECONDS {
            self.face_front();
            self.who = who;
        }
        self.seen = ctx.time;
        let x = ctx.input.mouse.0;
        // Over the figure the pointer is the interface's, before the press as well: a press the
        // interface doesn't keep goes on to the game's camera, which holds the pointer still.
        let over = ctx.over(&figure);
        if free && over && ctx.input.pressed[0] {
            self.turning = Some(x);
            ctx.input.captured = true;
        }
        if let Some(from) = self.turning {
            if ctx.input.down[0] {
                // The figure turns the way the pointer pulls its front: a drag to the right
                // brings its face round to the right, which is a smaller heading.
                self.turned = (self.turned - (x - from) * DEGREES_PER_POINT / scale) % 360.0;
                self.turning = Some(x);
                ctx.input.captured = true;
            } else {
                self.turning = None;
            }
        }
        self.turning.is_some()
    }
}
