//! The orbit camera an interface may choose in place of the game's own: it circles the player at
//! a distance the wheel sets, turned by the mouse or the look keys, and the player's movement can
//! follow where it looks.
//!
//! It is a camera of its own, beside the game's: its state is kept apart, so an interface that
//! puts it down leaves the game's camera where that one was. Where it stands is still found by the
//! game's own swept viewer sphere, so it stops at walls and floors as the game's camera does.
//! With Align Camera to Slope on it leans with the ground the player runs over, as the game's
//! camera does.

use pyreal_primitives::{Frame, Quat, Vec3};

use crate::camera::FreeCamera;

/// How the movement keys move the player while the orbit camera is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum MovementMode {
    /// Forward runs where the camera looks; Back turns the player round at once and runs toward
    /// the camera; the turning keys step sideways, as the strafe keys do.
    #[default]
    Camera,
    /// The game's own: Forward and Back move along the player's facing, and the turning keys
    /// turn, through a cast too. Moving ahead brings the camera round behind the player.
    Character,
    /// [`Self::Character`] with the original game's camera: it starts closer, trails the player,
    /// turns by its keys as fast as the original's did, and keeps the side of them it was turned to, going
    /// round with them as they turn, until Reset View.
    Classic,
}

impl MovementMode {
    /// Every mode, in the order Settings lists them.
    pub const ALL: [Self; 3] = [Self::Classic, Self::Character, Self::Camera];

    /// Whether the movement keys move and turn the player by their own facing.
    #[must_use]
    pub const fn by_character(self) -> bool {
        matches!(self, Self::Character | Self::Classic)
    }
}

/// What the interface chose for the orbit camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitSettings {
    pub movement: MovementMode,
    /// How far off it stands, in metres, as the player last zoomed it.
    pub distance: f32,
    /// Turn the camera the other way when the pointer moves sideways.
    pub reverse_x: bool,
    /// Tilt the camera the other way when the pointer moves up or down.
    pub reverse_y: bool,
    /// Under camera-based movement, step sideways at the game's sidestep pace instead of running
    /// the way the keys point.
    pub sidestep: bool,
    /// Radians the camera turns for one pixel of pointer movement.
    pub mouse_turn: f32,
    /// Radians a second the look keys turn it.
    pub key_turn: f32,
    /// How far it tilts down and up, in radians (down is negative).
    pub pitch_min: f32,
    pub pitch_max: f32,
    /// Metres the point it looks at is raised above where it would be, to look over the
    /// player's head; 0 looks where it always has.
    pub height: f32,
    /// Seconds it takes to come round behind the player when it does (after a turn of theirs, as
    /// they move ahead under character-based movement, or as the game turns them); 0 brings it
    /// round at once.
    pub recentre: f32,
    /// Zooming in past the closest distance puts the camera at the character's eyes.
    pub first_person: bool,
}

impl Default for OrbitSettings {
    fn default() -> Self {
        Self {
            movement: MovementMode::default(),
            distance: DEFAULT_DISTANCE,
            reverse_x: false,
            reverse_y: false,
            sidestep: false,
            mouse_turn: MOUSE_TURN,
            key_turn: KEY_TURN,
            pitch_min: PITCH_MIN,
            pitch_max: PITCH_MAX,
            height: 0.0,
            recentre: RECENTRE,
            first_person: true,
        }
    }
}

/// The ranges the adjustable settings are held to, whatever a settings file says.
pub mod limits {
    /// How far off it stands, metres.
    pub const DISTANCE: (f32, f32) = (super::MIN_DISTANCE, super::MAX_DISTANCE);
    /// Pointer turn, radians a pixel.
    pub const MOUSE_TURN: (f32, f32) = (0.001, 0.02);
    /// Key turn, radians a second.
    pub const KEY_TURN: (f32, f32) = (0.3, 6.0);
    /// The lowest the tilt may be set to go: from straight down to level.
    pub const PITCH_MIN: (f32, f32) = (-1.5, 0.0);
    /// The highest: from level to nearly straight up.
    pub const PITCH_MAX: (f32, f32) = (0.0, 1.5);
    /// The look point's raise, metres.
    pub const HEIGHT: (f32, f32) = (-1.0, 3.0);
    /// Seconds to come round behind the player: from at once to a second.
    pub const RECENTRE: (f32, f32) = (0.0, 1.0);
}

impl OrbitSettings {
    /// The settings `movement` starts with: under [`MovementMode::Classic`] the distance and the
    /// tilt limits of the original game's camera, whose look point is as high as this one's.
    #[must_use]
    pub fn defaults(movement: MovementMode) -> Self {
        let own = Self {
            movement,
            ..Self::default()
        };
        if own.classic() {
            Self {
                distance: ORIGINAL_DISTANCE,
                pitch_min: ORIGINAL_PITCH_MIN,
                pitch_max: ORIGINAL_PITCH_MAX,
                ..own
            }
        } else {
            own
        }
    }

    /// These settings with `movement` chosen: its own distance, tilt limits and height, the rest
    /// as they were.
    #[must_use]
    pub fn choosing(self, movement: MovementMode) -> Self {
        let new = Self::defaults(movement);
        Self {
            movement,
            distance: new.distance,
            pitch_min: new.pitch_min,
            pitch_max: new.pitch_max,
            height: new.height,
            ..self
        }
    }

    /// Whether it is the original game's camera ([`MovementMode::Classic`]).
    #[must_use]
    pub const fn classic(&self) -> bool {
        matches!(self.movement, MovementMode::Classic)
    }

    /// How far off its movement has it to begin with and its tilt there, where Reset View puts it.
    #[must_use]
    pub const fn start(&self) -> (f32, f32) {
        let distance = if self.classic() {
            ORIGINAL_DISTANCE
        } else {
            DEFAULT_DISTANCE
        };
        (distance, DEFAULT_PITCH)
    }

    /// These settings held to their ranges: a value out of range, or not a number, is brought
    /// back into it.
    #[must_use]
    pub fn held_to_ranges(self) -> Self {
        let hold = |v: f32, (lo, hi): (f32, f32), default: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                default
            }
        };
        Self {
            distance: hold(self.distance, limits::DISTANCE, self.start().0),
            mouse_turn: hold(self.mouse_turn, limits::MOUSE_TURN, MOUSE_TURN),
            key_turn: hold(self.key_turn, limits::KEY_TURN, KEY_TURN),
            pitch_min: hold(self.pitch_min, limits::PITCH_MIN, PITCH_MIN),
            pitch_max: hold(self.pitch_max, limits::PITCH_MAX, PITCH_MAX),
            height: hold(self.height, limits::HEIGHT, 0.0),
            recentre: hold(self.recentre, limits::RECENTRE, RECENTRE),
            ..self
        }
    }
}

/// How far above the player's feet the camera looks, in metres.
pub const PIVOT_HEIGHT: f32 = 1.5;
/// How close and how far the wheel brings the camera, in metres: at its closest the head and
/// shoulders fill the lower half of the view; at its farthest the character stands among the
/// buildings around it, still plain to see.
pub const MIN_DISTANCE: f32 = 1.0;
pub const MAX_DISTANCE: f32 = 15.0;
/// Where it starts, a little farther than the original game's.
pub const DEFAULT_DISTANCE: f32 = 3.5;
/// How far from the point it looks at the original game's camera stood: 2.75 m behind it and
/// 0.825 m above, and its tilt.
pub const ORIGINAL_DISTANCE: f32 = 2.871_084;
pub const ORIGINAL_PITCH: f32 = -0.291_457;
/// How far the original game's camera tilted: down to just short of overhead, and up until it stood
/// 1.2 m to the side of the point it looks at (at its own distance), below which it went no lower.
pub const ORIGINAL_PITCH_MIN: f32 = limits::PITCH_MIN.0;
pub const ORIGINAL_PITCH_MAX: f32 = 1.139_597;
/// How far above the middle of the screen the point it looks at is shown, as a share of the screen's
/// height. The original game's world stood over the bottom 100 of its 600 lines, so its middle was
/// 50 higher.
pub const VIEW_LIFT: f32 = 1.0 / 12.0;
/// How far off it stands in the map view, in metres, and its tilt there, nearly straight down:
/// the original game's.
pub const MAP_DISTANCE: f32 = 450.0;
pub const MAP_PITCH: f32 = -1.299_849;
/// The floor view, looking steeply down on the character from close above, as the original game's:
/// how far off it opens, how near and far the look keys bring it (the original's nearest was
/// inside the character), how far the point it looks at is raised toward the top of the screen,
/// and how fast the keys move it, in metres a second (0.2 a frame at 60 frames a second).
pub const FLOOR_DISTANCE: f32 = 2.0;
pub const FLOOR_NEAR: f32 = MIN_DISTANCE;
pub const FLOOR_FAR: f32 = 10.0;
pub const FLOOR_RISE: f32 = 0.75;
pub const FLOOR_RATE: f32 = 12.0;
/// How quickly a camera that trails the character closes on them and comes round after their turns,
/// as an ease rate. The original game's closed 0.15 of the way (its default stiffness of 0.45, ten
/// times over, for a tick) thirty times a second: this is that at any frame rate.
pub const TRAIL_EASE: f32 = 4.875_568;
/// The furthest the view trails behind a character the mouse turns, in radians: as far as the
/// original game's did at the fastest it let the mouse turn them. Turned further than that, it
/// comes the rest of the way as quickly as a camera that does not trail ([`TURN_EASE`]).
pub const STEER_TRAIL: f32 = 0.56;
/// How fast the original game's camera keys turned and tilted it, in radians a second: 8 degrees
/// times its default adjustment speed of 40.
pub const ORIGINAL_KEY_TURN: f32 = 40.0 * crate::camera::CAMERA_ANGLE_STEP;
/// The furthest the character moves in one frame, in metres, with the camera still trailing; one
/// moved further was put down somewhere else.
pub const TRAIL_STEP: f32 = 4.0;
/// How far one notch of the wheel moves it.
pub const ZOOM_STEP: f32 = 1.0;
/// How far it tilts down and up at the character's eyes, in radians, whatever the settings say.
pub const FIRST_PERSON_PITCH: f32 = 1.4;
/// Its tilt: where it starts, a little above the player looking down, and how far it goes (down
/// is negative). [`VIEW_LIFT`] tips the view down 5 to 6 degrees more, so that it starts facing
/// down as far as the original game's did ([`ORIGINAL_PITCH`]).
pub const DEFAULT_PITCH: f32 = -0.2;
pub const PITCH_MIN: f32 = -1.35;
pub const PITCH_MAX: f32 = 0.9;
/// Radians the camera turns for one pixel of pointer movement.
pub const MOUSE_TURN: f32 = 0.005;
/// Radians a second the look keys turn it.
pub const KEY_TURN: f32 = 1.6;
/// How fast the mouse moves across, in its own units a second, to turn the player while a spell
/// is cast.
const MOUSE_TURN_RATE: f32 = 40.0;

/// Seconds the mouse's movement is counted over for its pace: a moment, whatever the frame rate.
const MOUSE_TURN_WINDOW: f32 = 0.06;

/// Seconds a turn of the mouse's is kept after its pace drops, over the gaps between its reports.
const MOUSE_TURN_KEEP: f32 = 0.1;

/// The mouse turning the player while a spell is cast: its movement across lately (fading with
/// time), the way it turns them (-1 left, 1 right, 0 not), and how long that is still kept.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct CastMouse {
    moved: f32,
    way: f32,
    keep: f32,
}

/// Radians a second a look stick pushed all the way turns it, and tilts it.
pub const STICK_TURN: f32 = 2.6;
pub const STICK_TILT: f32 = 1.6;
/// How far a movement stick is pushed along an axis, from 0 to 1, before that axis moves the
/// player under character-based movement, where the stick stands in for the movement keys.
pub const STICK_ENGAGE: f32 = 0.35;
/// How quickly what is shown closes on where the camera is set, per second: the turn and tilt
/// quickly, the distance more gently. Each frame takes
/// `1 - e^(-rate * dt)` of the gap, so the ease is the same at any frame rate.
pub const TURN_EASE: f32 = 22.0;
pub const DISTANCE_EASE: f32 = 9.0;
/// Notches a second a held zoom key moves it, once it has been held [`ZOOM_HOLD_DELAY`] seconds.
pub const ZOOM_RATE: f32 = 6.0;
pub const ZOOM_HOLD_DELAY: f32 = 0.3;

/// The orbit camera's state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    /// Where it looks, as the free camera's yaw: radians counter-clockwise from north.
    pub yaw: f32,
    /// Positive looks up.
    pub pitch: f32,
    /// How far it stands from the point it looks at, before walls bring it closer.
    pub distance: f32,
    /// Turned round to look at the player's front, while that is held.
    pub front_view: bool,
    pub settings: OrbitSettings,
    /// Whether it has been set behind the player yet.
    pub placed: bool,
    /// A look stick's push, each axis from -1 to 1 (right and up positive), which turns it every
    /// frame for as long as it is held.
    pub stick: (f32, f32),
    /// The game is turning the player itself (toward what they cast at, use or fight), and the
    /// camera comes round behind them as they turn.
    pub follow_behind: bool,
    /// The player turned it by turning themselves, and it goes on round until it is directly
    /// behind them, after the turning stops too, unless it is turned by hand meanwhile.
    pub settling_behind: bool,
    /// The player's own turn carries it round with them: while they turn, and once they stop,
    /// until the body is drawn facing the way they stopped, unless it is turned by hand or held
    /// meanwhile.
    pub carried: bool,
    /// How fast, in radians a second, it is swinging round behind the player of its own accord,
    /// over and above any turn of the player's carrying it.
    swing: f32,
    /// A zoom held: `1` closer, `-1` further, `0` none; and for how long.
    zoom_hold: f32,
    zoom_held_for: f32,
    /// What is shown: the turn, tilt and distance easing toward the ones set, and the point it
    /// looks at easing toward the player. `None` until the first frame is shown.
    shown: Option<Shown>,
    /// How it is shown leaning with the ground, easing toward the lean of the ground: the way
    /// ahead of the player laid into it, in the player's own frame (`x` right, `y` ahead, `z` up),
    /// so `(0, 1, 0)` is level. `None` until the first frame is shown.
    slope: Option<Vec3>,
    /// At the character's eyes rather than behind them.
    pub first_person: bool,
    /// The tilt it had behind the character, given back when it leaves their eyes.
    third_person_pitch: f32,
    /// Far above the character, looking down on the land. Its own distance and tilt are kept for
    /// when it comes back.
    pub map_view: bool,
    /// Close above the character, looking steeply down ([`FLOOR_DISTANCE`]); how far off it is
    /// there. Its own distance and tilt are kept for when it comes back.
    pub floor_view: bool,
    floor_distance: f32,
    /// The map or floor view was opened from the character's eyes, and goes back to them.
    above_from_eyes: bool,
    /// The way the character is drawn facing, as a yaw, which the floor view keeps to.
    pub player_yaw: f32,
    /// How fast the character turns, in radians a second, once it is known.
    pub player_turn: Option<f32>,
    /// How far the point it is shown looking at is from the character's own, while it trails them.
    trail: Vec3,
    /// How far round, and how far up, it is shown from where it would be had it not trailed the
    /// turns the character, the mouse and the look keys make, in radians.
    turn_trail: f32,
    tilt_trail: f32,
    /// The mouse turns the character with it, rather than going round them.
    pub steers: bool,
}

/// The orbit camera as it is shown this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown {
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// How far the point it looks at is raised toward the top of the screen, in the floor view.
    rise: f32,
    pivot: Vec3,
}

/// `pivot` raised by `rise` toward the top of the screen of a view turned `yaw` and tilted `pitch`.
fn raised(pivot: Vec3, yaw: f32, pitch: f32, rise: f32) -> Vec3 {
    use pyreal_primitives::num::math::{cosf, sinf};
    if rise == 0.0 {
        return pivot;
    }
    Vec3::new(
        pivot.x + sinf(yaw) * sinf(pitch) * rise,
        pivot.y - cosf(yaw) * sinf(pitch) * rise,
        pivot.z + cosf(pitch) * rise,
    )
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: DEFAULT_PITCH,
            distance: DEFAULT_DISTANCE,
            front_view: false,
            settings: OrbitSettings::default(),
            placed: false,
            stick: (0.0, 0.0),
            follow_behind: false,
            settling_behind: false,
            carried: false,
            swing: 0.0,
            zoom_hold: 0.0,
            zoom_held_for: 0.0,
            shown: None,
            slope: None,
            first_person: false,
            third_person_pitch: DEFAULT_PITCH,
            map_view: false,
            floor_view: false,
            floor_distance: FLOOR_DISTANCE,
            above_from_eyes: false,
            player_yaw: 0.0,
            player_turn: None,
            trail: Vec3::ZERO,
            turn_trail: 0.0,
            tilt_trail: 0.0,
            steers: false,
        }
    }
}

/// The way ahead of the player in their own frame, on level ground.
pub const LEVEL: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// How quickly the camera comes to lean with the ground and back, as an ease rate: the game
/// camera's own, ten times its default stiffness of 0.45 a second.
pub const SLOPE_EASE: f32 = 4.5;

/// How far to either side of the line behind the player, in metres, the camera may stand and
/// still lean with the ground, as the game's camera leans only from behind.
pub const SLOPE_SIDE: f32 = 1.0;

/// The steepest the ground's lean may leave the eye above or below the player, in radians:
/// short of overhead, so the view never turns round.
pub const STEEPEST_LEAN: f32 = 1.55;

/// `away` (the eye from the pivot, leaned with the ground) held to [`STEEPEST_LEAN`] above or
/// below the level, measured along the way `before` (the eye unleaned) stood off the player.
fn steepest(away: Vec3, before: Vec3) -> Vec3 {
    use pyreal_primitives::num::math::{atan2f, cosf, sinf};
    let len = (away.x * away.x + away.y * away.y + away.z * away.z).sqrt();
    let flat = (before.x * before.x + before.y * before.y).sqrt();
    if len < 1e-6 || flat < 1e-6 {
        return away;
    }
    let (bx, by) = (before.x / flat, before.y / flat);
    let elevation = atan2f(away.z, away.x * bx + away.y * by);
    if elevation.abs() <= STEEPEST_LEAN {
        return away;
    }
    let e = STEEPEST_LEAN.copysign(elevation);
    let out = len * cosf(e);
    Vec3::new(bx * out, by * out, len * sinf(e))
}

/// Whether a camera standing `away` from the point it looks at past a player facing `heading`
/// (degrees clockwise from north) leans with the ground: behind the player, and no more than
/// [`SLOPE_SIDE`] to either side of the line behind them.
#[must_use]
pub fn leans_from(away: Vec3, heading: f32) -> bool {
    let h = heading.to_radians();
    let (s, c) = (
        pyreal_primitives::num::math::sinf(h),
        pyreal_primitives::num::math::cosf(h),
    );
    let ahead = away.x * s + away.y * c;
    let across = away.x * c - away.y * s;
    ahead <= 0.0 && across.abs() <= SLOPE_SIDE
}

/// How fast the orbit camera is let back out once what was in its way is gone: the share of the
/// rest it closes in a second, as an ease rate.
pub const CLEAR_EASE: f32 = 5.0;

/// How far short of where it is set the orbit camera is shown, from how far short it was shown
/// last frame and how far short the way allows it now: in at once, out at [`CLEAR_EASE`].
#[must_use]
pub fn eased_shortfall(shown: f32, now: f32, dt: f32) -> f32 {
    if now >= shown {
        now
    } else {
        shown + (now - shown) * ease_share(CLEAR_EASE, dt)
    }
}

/// Seconds the orbit camera takes to come round behind the player, unless its settings say
/// otherwise: quick and firm.
pub const RECENTRE: f32 = 0.2;

/// The swing round behind is a critically damped spring, which starts and stops smoothly and
/// never swings past. Its rate is this over the recentre time, so that in that time it closes all
/// but a hundredth of the way from wherever it starts: `(1 + u) e^-u` is a hundredth here.
const RECENTRE_SPRING: f32 = 6.638_352;

/// How close to directly behind, in radians, a camera settling after a turn counts as there.
const SETTLED: f32 = 0.002;

/// How near, in degrees, the body is drawn to the way the player's turn left it facing when the
/// camera that turn carried stops with it.
pub const CARRIED_UNTIL: f32 = 0.001;

/// Whether the orbit camera comes round behind the player: while the game turns them itself
/// (`moved_by_game`, a move or turn toward something used, cast at or fought), unless the player
/// steers them (`steered`) or holds a mouse button, which keeps the camera where it is.
#[must_use]
pub fn follows_behind(steered: bool, button_held: bool, moved_by_game: bool) -> bool {
    moved_by_game && !steered && !button_held
}

/// The share of a gap an ease at `rate` closes in `dt` seconds.
fn ease_share(rate: f32, dt: f32) -> f32 {
    1.0 - pyreal_primitives::num::math::expf(-rate * dt.max(0.0))
}

/// The free camera's yaw for a heading in degrees clockwise from north.
fn yaw_of_heading(degrees: f32) -> f32 {
    -degrees.to_radians()
}

/// `angle` brought into `(-pi, pi]`.
fn wrap(angle: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let a = angle.rem_euclid(tau);
    if a > std::f32::consts::PI {
        a - tau
    } else {
        a
    }
}

impl OrbitCamera {
    /// Stand behind a player facing `heading` (degrees clockwise from north), looking the way
    /// they face.
    pub fn place_behind(&mut self, heading: f32) {
        self.yaw = yaw_of_heading(heading);
        self.placed = true;
    }

    /// Turn it by a pointer movement of `(dx, dy)` pixels: moving right looks further right (the
    /// camera swings left round the player) and moving up looks further up (the camera sinks),
    /// each the other way when the settings reverse it.
    pub fn rotate(&mut self, dx: f32, dy: f32) {
        if dx != 0.0 {
            self.leave_floor_view();
        }
        let x = if self.settings.reverse_x { -1.0 } else { 1.0 };
        let y = if self.settings.reverse_y { -1.0 } else { 1.0 };
        let s = self.settings;
        self.turn_trailed(-dx * s.mouse_turn * x);
        self.tilt_trailed(-dy * s.mouse_turn * y);
        if dx != 0.0 {
            self.let_go_of_player();
        }
    }

    /// Turn it for `dt` seconds of the look keys held: left, right, up, down. Turning leaves the
    /// floor view, where looking down brings it higher and looking up lower.
    pub fn turn_held(&mut self, left: bool, right: bool, up: bool, down: bool, dt: f32) {
        if left || right {
            self.leave_floor_view();
            self.let_go_of_player();
        }
        let axis = |neg: bool, pos: bool| f32::from(u8::from(pos)) - f32::from(u8::from(neg));
        if self.floor_view {
            self.floor_distance = (self.floor_distance + FLOOR_RATE * dt * axis(up, down))
                .clamp(FLOOR_NEAR, FLOOR_FAR);
        }
        let turn = self.key_turn();
        self.turn_trailed(turn * dt * axis(right, left));
        self.tilt_trailed(turn * dt * axis(down, up));
    }

    /// Whether what is shown comes after its turns as the original game's camera did
    /// ([`TRAIL_EASE`]).
    fn trails(&self) -> bool {
        self.settings.classic() && !self.map_view && !self.first_person && self.shown.is_some()
    }

    /// Turn where it is set by `r` radians counter-clockwise, what is shown trailing after it when
    /// it trails: no further than [`STEER_TRAIL`] while the mouse turns the character.
    fn turn_trailed(&mut self, r: f32) {
        self.yaw = wrap(self.yaw + r);
        if self.trails() {
            let most = if self.steers {
                STEER_TRAIL.max(self.turn_trail.abs())
            } else {
                f32::INFINITY
            };
            self.turn_trail = (self.turn_trail - r).clamp(-most, most);
        }
    }

    /// Tilt where it is set by `r` radians up, within its limits, what is shown trailing after it
    /// when it trails. The map and floor views' tilt is their own.
    fn tilt_trailed(&mut self, r: f32) {
        if self.map_view || self.floor_view {
            return;
        }
        let (lo, hi) = self.pitch_range();
        let was = self.pitch;
        self.pitch = (was + r).clamp(lo, hi);
        if self.trails() {
            self.tilt_trail -= self.pitch - was;
        }
    }

    /// Radians a second the look keys turn it: as its settings say, or for the original game's
    /// camera as fast as that one's did, which at the character's eyes was as fast as they turn.
    #[must_use]
    pub fn key_turn(&self) -> f32 {
        match self.player_turn {
            _ if !self.settings.classic() => self.settings.key_turn,
            Some(turn) if self.first_person => turn,
            _ => ORIGINAL_KEY_TURN,
        }
    }

    /// Whether the player moving or turning brings it round behind them. Without it, it keeps the
    /// side of them it was turned to. At their eyes it always looks the way they face, and under
    /// camera-based movement the way it looks is the player's own.
    #[must_use]
    pub fn comes_behind(&self) -> bool {
        !self.settings.classic() || self.first_person
    }

    /// Open the map view, far above the character, or go back to where it was. It is shown there
    /// at once.
    pub fn toggle_map_view(&mut self) {
        if self.map_view {
            self.leave_map_view();
            self.set_first_person(self.above_from_eyes);
        } else {
            // From the floor view it goes back to where that was opened, as the original's did.
            if !std::mem::take(&mut self.floor_view) {
                self.above_from_eyes = self.first_person;
            }
            self.set_first_person(false);
            self.map_view = true;
            self.shown = None;
            self.slope = None;
        }
    }

    /// Open the floor view, looking steeply down on the character from close above, or go back to
    /// where it was; from the map view, go back to where that was opened.
    pub fn toggle_floor_view(&mut self) {
        if self.map_view {
            self.toggle_map_view();
        } else if self.floor_view {
            self.leave_floor_view();
        } else {
            self.above_from_eyes = self.first_person;
            self.set_first_person(false);
            self.floor_view = true;
            self.floor_distance = FLOOR_DISTANCE;
        }
    }

    /// Out of the floor view, back to where it was opened.
    fn leave_floor_view(&mut self) {
        if std::mem::take(&mut self.floor_view) {
            self.set_first_person(self.above_from_eyes);
        }
    }

    /// Out of the map view, shown at once where it was before.
    fn leave_map_view(&mut self) {
        if self.map_view {
            self.map_view = false;
            self.shown = None;
            self.slope = None;
        }
    }

    /// Whether it has been shown anywhere yet since it was last put somewhere new.
    #[must_use]
    pub const fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// `dt` seconds of trailing a character drawn moving by `moved`: left behind by the movement,
    /// and closing on them as the original game's camera did.
    pub fn trail_player(&mut self, moved: Vec3, dt: f32) {
        use pyreal_primitives::frame::V3 as _;
        if !self.settings.classic()
            || self.map_view
            || self.shown.is_none()
            || moved.mag2() > TRAIL_STEP * TRAIL_STEP
        {
            self.trail = Vec3::ZERO;
            return;
        }
        // At the character's eyes it is where they are.
        let kept = (1.0 - ease_share(TRAIL_EASE, dt)) * (1.0 - self.first_person_share());
        self.trail = self.trail.sub(moved).mul(kept);
    }

    /// Turn it for `dt` seconds of the look stick as [`Self::stick`] holds it: pushed right it looks
    /// further right and pushed up it looks further up, each the other way when the settings
    /// reverse it, faster the further it is pushed.
    pub fn turn_stick(&mut self, dt: f32) {
        let (x, y) = self.stick;
        if x == 0.0 && y == 0.0 {
            return;
        }
        // A turn of the stick is the player's own, and stops the camera settling behind.
        if x != 0.0 {
            self.leave_floor_view();
            self.let_go_of_player();
        }
        let rx = if self.settings.reverse_x { -1.0 } else { 1.0 };
        let ry = if self.settings.reverse_y { -1.0 } else { 1.0 };
        self.yaw = wrap(self.yaw - x * STICK_TURN * dt * rx);
        let (lo, hi) = self.pitch_range();
        if !self.map_view && !self.floor_view {
            self.pitch = (self.pitch + y * STICK_TILT * dt * ry).clamp(lo, hi);
        }
    }

    /// Bring it `notches` of the wheel closer (or further, for a negative count). Closer from the
    /// closest distance goes to the character's eyes, when the settings allow it, and further from
    /// there comes back out to the closest distance. Either way it leaves the map and floor views.
    pub fn zoom(&mut self, notches: f32) {
        if notches != 0.0 {
            self.leave_floor_view();
        }
        if self.map_view {
            if notches != 0.0 {
                self.leave_map_view();
            }
            return;
        }
        if self.first_person {
            if notches < 0.0 {
                self.set_first_person(false);
            }
            return;
        }
        if notches > 0.0 && self.distance <= MIN_DISTANCE {
            self.set_first_person(true);
            return;
        }
        self.distance = (self.distance - notches * ZOOM_STEP).clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// The distance the player has zoomed it to since last asked, for the settings to keep: not
    /// while it is at the character's eyes.
    pub fn take_zoomed(&mut self) -> Option<f32> {
        #[allow(clippy::float_cmp)] // LINT-OK: moved at all, or not
        if self.first_person || self.distance == self.settings.distance {
            return None;
        }
        self.settings.distance = self.distance;
        Some(self.distance)
    }

    /// Go to the character's eyes, looking level, or back out to the closest distance with the
    /// tilt it had. Going in is refused when the settings turn first person off.
    pub fn set_first_person(&mut self, on: bool) {
        if on {
            self.leave_map_view();
            self.floor_view = false;
        }
        if on == self.first_person || (on && !self.settings.first_person) {
            return;
        }
        self.first_person = on;
        self.distance = MIN_DISTANCE;
        if on {
            self.third_person_pitch = self.pitch;
            self.pitch = 0.0;
        } else {
            let s = self.settings;
            self.pitch = self.third_person_pitch.clamp(s.pitch_min, s.pitch_max);
        }
    }

    /// Back to where it starts, as the game's Reset View: out of the character's eyes, at its
    /// starting distance and tilt, and coming round behind them.
    pub fn reset_view(&mut self) {
        self.leave_map_view();
        self.floor_view = false;
        self.first_person = false;
        let s = self.settings;
        let (distance, pitch) = s.start();
        self.distance = distance;
        self.pitch = pitch.clamp(s.pitch_min, s.pitch_max);
        self.settling_behind = true;
    }

    /// How far it may tilt down and up: the settings' limits behind the character, and nearly
    /// straight down and up at their eyes.
    #[must_use]
    pub fn pitch_range(&self) -> (f32, f32) {
        if self.first_person {
            (-FIRST_PERSON_PITCH, FIRST_PERSON_PITCH)
        } else {
            (self.settings.pitch_min, self.settings.pitch_max)
        }
    }

    /// The tilt it is set at: the map and floor views' own there.
    #[must_use]
    pub fn set_pitch(&self) -> f32 {
        if self.map_view || self.floor_view {
            MAP_PITCH
        } else {
            self.pitch
        }
    }

    /// How far it stands from the point it looks at once it has eased there: nowhere at the
    /// character's eyes.
    #[must_use]
    pub fn set_distance(&self) -> f32 {
        if self.map_view {
            MAP_DISTANCE
        } else if self.floor_view {
            self.floor_distance
        } else if self.first_person {
            0.0
        } else {
            self.distance
        }
    }

    /// How far the point it looks at is set raised toward the top of the screen.
    fn set_rise(&self) -> f32 {
        if self.floor_view {
            FLOOR_RISE
        } else {
            0.0
        }
    }

    /// How far it is shown on its way to the character's eyes, from 0 behind them to 1 at their
    /// eyes, as its distance eases in and out.
    #[must_use]
    pub fn first_person_share(&self) -> f32 {
        let d = self.shown.map_or(self.set_distance(), |s| s.distance);
        let share = (1.0 - d / MIN_DISTANCE).clamp(0.0, 1.0);
        // Smoothed at both ends, so the look point sets off and arrives gently.
        share * share * (3.0 - 2.0 * share)
    }

    /// A zoom begun, closer for `closer`: one notch at once, as a turn of the wheel gives, and
    /// on at a steady rate while it stays held, as a key gives.
    pub fn start_zoom(&mut self, closer: bool) {
        let dir = if closer { 1.0 } else { -1.0 };
        self.zoom(dir);
        self.zoom_hold = dir;
        self.zoom_held_for = 0.0;
    }

    /// A zoom let go.
    pub fn stop_zoom(&mut self) {
        self.zoom_hold = 0.0;
    }

    /// `dt` seconds of a held zoom.
    pub fn step_zoom(&mut self, dt: f32) {
        if self.zoom_hold == 0.0 {
            return;
        }
        self.zoom_held_for += dt;
        if self.zoom_held_for > ZOOM_HOLD_DELAY {
            self.zoom(self.zoom_hold * ZOOM_RATE * dt);
        }
    }

    /// Swing it `dt` seconds of the way round behind a player facing `heading` (degrees clockwise
    /// from north), in the time its settings give, or at once: setting off and slowing smoothly,
    /// never past directly behind, and the same at any frame rate. What is shown swings with it,
    /// so the swing is what is seen.
    pub fn ease_behind(&mut self, heading: f32, dt: f32) {
        let off = wrap(self.yaw - yaw_of_heading(heading));
        let time = self.settings.recentre;
        let mut next = 0.0;
        if time > 0.0 {
            // The spring stepped exactly, rather than a frame's slope at a time, so any number
            // of frames over the same time leave it in the same place.
            let rate = RECENTRE_SPRING / time;
            let dt = dt.max(0.0);
            let fade = pyreal_primitives::num::math::expf(-rate * dt);
            let push = (self.swing + rate * off) * dt;
            next = (off + push) * fade;
            self.swing = (self.swing - rate * push) * fade;
        }
        // Brought to directly behind, or carried past it by a swing begun when the player faced
        // elsewhere: it stops there.
        if next * off <= 0.0 {
            next = 0.0;
            self.swing = 0.0;
        }
        self.turn_by(next - off);
    }

    /// Bring it `dt` seconds on round behind a player facing `heading`, while it is settling after
    /// a turn of theirs: it goes on after the turning stops, and settles once directly behind.
    pub fn settle_behind(&mut self, heading: f32, dt: f32) {
        if !self.settling_behind {
            return;
        }
        self.ease_behind(heading, dt);
        let rest = wrap(yaw_of_heading(heading) - self.yaw);
        if rest.abs() < SETTLED {
            self.turn_by(rest);
            self.settling_behind = false;
            self.swing = 0.0;
        }
    }

    /// Turn it, and what is shown, by `r` radians counter-clockwise.
    fn turn_by(&mut self, r: f32) {
        self.yaw = wrap(self.yaw + r);
        if let Some(s) = &mut self.shown {
            s.yaw = wrap(s.yaw + r);
        }
    }

    /// Set it behind the player afresh on the next frame, and show it there at once rather than
    /// turning it across from where it was: the player has been put down somewhere new. Its tilt
    /// and distance are kept.
    pub fn place_anew(&mut self) {
        self.placed = false;
        self.shown = None;
        self.slope = None;
        self.trail = Vec3::ZERO;
        self.let_go_of_player();
    }

    /// Set it looking the way a player facing `heading` does; what is shown eases round after it.
    pub fn look_along(&mut self, heading: f32) {
        self.yaw = wrap(yaw_of_heading(heading));
        self.let_go_of_player();
    }

    /// Turned by hand, or held by a mouse button: it no longer goes on round with the player's turn
    /// or settles behind them.
    pub fn let_go_of_player(&mut self) {
        self.carried = false;
        self.settling_behind = false;
        self.swing = 0.0;
    }

    /// Turn where it is set by `degrees` clockwise; what is shown eases round after it.
    pub fn turn_on(&mut self, degrees: f32) {
        self.yaw = wrap(self.yaw - degrees.to_radians());
    }

    /// Turn it with the player, who turned by `degrees` clockwise: it keeps its place behind them
    /// as they turn. What is shown turns at once too, so it rides with them without lagging, except
    /// that the original game's camera comes round after them ([`TRAIL_EASE`]). It goes on round
    /// behind them when it is to come behind ([`Self::comes_behind`]).
    pub fn turn_with_player(&mut self, degrees: f32) {
        if self.comes_behind() {
            self.settling_behind = true;
        }
        let turn = -degrees.to_radians();
        if self.trails() {
            self.yaw = wrap(self.yaw + turn);
            self.turn_trail -= turn;
        } else {
            self.turn_by(turn);
        }
    }

    /// Ease what is shown `dt` seconds toward where the camera is set, looking at `pivot`, which
    /// it follows exactly unless it trails ([`Self::trail_player`]); the first frame is taken at
    /// once.
    pub fn ease(&mut self, pivot: Vec3, dt: f32) {
        use pyreal_primitives::frame::V3 as _;
        let pivot = pivot.add(self.trail);
        let (yaw, pitch, rise) = (self.view_yaw(), self.set_pitch(), self.set_rise());
        let target = Shown {
            yaw,
            pitch,
            distance: self.set_distance(),
            rise,
            pivot: raised(pivot, yaw, pitch, rise),
        };
        let kept = (1.0 - ease_share(TRAIL_EASE, dt)) * (1.0 - self.first_person_share());
        let Some(s) = &mut self.shown else {
            self.shown = Some(target);
            self.turn_trail = 0.0;
            self.tilt_trail = 0.0;
            return;
        };
        // The point it looks at is the body where it is drawn, which moves smoothly every frame:
        // followed exactly, so the body stands still on the screen while the world goes by.
        let k = ease_share(TURN_EASE, dt);
        let ahead = wrap(s.yaw - self.turn_trail);
        self.turn_trail *= kept;
        s.yaw = wrap(ahead + wrap(target.yaw - ahead) * k + self.turn_trail);
        let level = s.pitch - self.tilt_trail;
        self.tilt_trail *= kept;
        s.pitch = level + (target.pitch - level) * k + self.tilt_trail;
        let k = ease_share(DISTANCE_EASE, dt);
        s.distance += (target.distance - s.distance) * k;
        s.rise += (rise - s.rise) * k;
        if (rise - s.rise).abs() < 1e-4 {
            s.rise = rise;
        }
        s.pivot = raised(pivot, s.yaw, s.pitch, s.rise);
    }

    /// Where it is shown standing and looking this frame, as [`Self::ease`] left it; where it is
    /// set, looking at `pivot`, before the first ease.
    #[must_use]
    pub fn shown_eye(&self, pivot: Vec3) -> Frame {
        let Some(s) = self.shown else {
            return self.eye(pivot);
        };
        let look = FreeCamera::new(Vec3::ZERO, s.yaw, s.pitch).forward();
        let origin = Vec3::new(
            s.pivot.x - look.x * s.distance,
            s.pivot.y - look.y * s.distance,
            s.pivot.z - look.z * s.distance,
        );
        FreeCamera::new(origin, s.yaw, s.pitch).frame()
    }

    /// The point it is shown looking at this frame.
    #[must_use]
    pub fn shown_pivot(&self, pivot: Vec3) -> Vec3 {
        self.shown.map_or(pivot, |s| s.pivot)
    }

    /// Ease how it is shown leaning `dt` seconds toward `ahead`, the way ahead of the player laid
    /// into the ground, in their own frame ([`LEVEL`] on level ground or when it is not to lean);
    /// the first frame is taken at once.
    pub fn ease_slope(&mut self, ahead: Vec3, dt: f32) {
        use pyreal_primitives::frame::V3 as _;
        let Some(s) = &mut self.slope else {
            self.slope = Some(ahead);
            return;
        };
        let mut v = s.add(ahead.sub(*s).mul(ease_share(SLOPE_EASE, dt)));
        if v.normalize_check_small() {
            v = ahead;
        }
        *s = v;
    }

    /// `eye`, which stands off `pivot` and looks at it, leaned with the ground as it is shown: its
    /// place about `pivot` turned, in the frame of a player facing `heading` (degrees clockwise
    /// from north), as the way ahead is turned from level to the lean, and aimed back at `pivot`
    /// without a roll. Level, it is `eye` as it was.
    #[must_use]
    pub fn leaned_eye(&self, eye: Frame, pivot: Vec3, heading: f32) -> Frame {
        use pyreal_primitives::frame::{
            globaltolocalvec, l2g, localtoglobalvec, set_heading, set_vector_heading, V3 as _,
        };
        let Some(ahead) = self.slope else {
            return eye;
        };
        if ahead.x.abs() < 1e-6 && ahead.z.abs() < 1e-6 {
            return eye;
        }
        let mut facing = Frame::new(Vec3::ZERO, Quat::IDENTITY);
        set_heading(&mut facing, heading);
        let facing = l2g(facing.rotation);
        let mut lean = Frame::new(Vec3::ZERO, Quat::IDENTITY);
        set_vector_heading(&mut lean, ahead);
        let before = eye.origin.sub(pivot);
        // At the character's eyes it stands on the point it looks at, with nothing to turn.
        if before.mag2() < 1e-6 {
            return eye;
        }
        let away = globaltolocalvec(facing, before);
        let away = steepest(
            localtoglobalvec(facing, localtoglobalvec(l2g(lean.rotation), away)),
            before,
        );
        let mut out = Frame::new(pivot.add(away), eye.rotation);
        set_vector_heading(&mut out, away.mul(-1.0));
        out
    }

    /// The way it looks as it is shown, in degrees clockwise from north: turned round while the
    /// front view is held, and where its easing has brought it this frame.
    #[must_use]
    pub fn facing_degrees(&self) -> f32 {
        let yaw = self.shown.map_or_else(|| self.view_yaw(), |s| s.yaw);
        (-yaw.to_degrees()).rem_euclid(360.0)
    }

    /// Where it looks this frame: its own way, or back at the player while the front view is held.
    /// The floor view is squarely behind the player, unless they move by the way it looks.
    #[must_use]
    pub fn view_yaw(&self) -> f32 {
        let yaw = if self.floor_view && self.settings.movement.by_character() {
            self.player_yaw
        } else {
            self.yaw
        };
        if self.front_view {
            wrap(yaw + std::f32::consts::PI)
        } else {
            yaw
        }
    }

    /// The point it looks at for a player whose feet are at `feet`.
    #[must_use]
    pub fn pivot(feet: Vec3) -> Vec3 {
        Vec3::new(feet.x, feet.y, feet.z + PIVOT_HEIGHT)
    }

    /// The point it looks at for a player whose feet are at `feet`, raised by the settings' height.
    #[must_use]
    pub fn raised_pivot(&self, feet: Vec3) -> Vec3 {
        let p = Self::pivot(feet);
        Vec3::new(p.x, p.y, p.z + self.settings.height)
    }

    /// Take `settings`, held to their ranges, with the tilt brought inside the limits they set. A
    /// distance set there brings it to that distance, and going to the original game's camera, or
    /// back from it, starts its tilt afresh.
    pub fn apply_settings(&mut self, settings: OrbitSettings) {
        let s = settings.held_to_ranges();
        #[allow(clippy::float_cmp)] // LINT-OK: the same value handed back, or another
        if s.distance != self.settings.distance {
            self.set_first_person(false);
            self.distance = s.distance;
        }
        if s.classic() != self.settings.classic() {
            self.pitch = s.start().1;
        }
        self.settings = s;
        if !s.first_person {
            self.set_first_person(false);
        }
        let (lo, hi) = self.pitch_range();
        self.pitch = self.pitch.clamp(lo, hi);
    }

    /// Where it would stand looking at `pivot`, and which way it looks: the frame the renderer
    /// draws from, before walls bring it closer.
    #[must_use]
    pub fn eye(&self, pivot: Vec3) -> Frame {
        let yaw = self.view_yaw();
        let pitch = self.set_pitch();
        let pivot = raised(pivot, yaw, pitch, self.set_rise());
        let look = FreeCamera::new(Vec3::ZERO, yaw, pitch).forward();
        let d = self.set_distance();
        let origin = Vec3::new(
            pivot.x - look.x * d,
            pivot.y - look.y * d,
            pivot.z - look.z * d,
        );
        FreeCamera::new(origin, yaw, pitch).frame()
    }

    /// The heading, in degrees clockwise from north, a player moving with the camera faces: where
    /// it looks, or straight away from it when `away`. The front view is left out, so holding it
    /// does not turn the player's way round.
    #[must_use]
    pub fn movement_heading(&self, away: bool) -> f32 {
        let heading = -self.yaw.to_degrees() + if away { 180.0 } else { 0.0 };
        heading.rem_euclid(360.0)
    }
}

/// The movement keys held, as the orbit camera's movement reads them, both mouse buttons held
/// together, which run forward, and a movement stick pushed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HeldMovement {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    /// Both mouse buttons are held: forward, where the camera looks.
    pub mouse: bool,
    /// A movement stick pushed, under camera-based movement: right and ahead, each from -1 to 1,
    /// against the camera's view.
    pub stick: Option<(f32, f32)>,
}

impl HeldMovement {
    /// Whether any of them is held.
    #[must_use]
    pub fn any(&self) -> bool {
        self.ahead() != 0 || self.forward || self.back || self.side() != 0 || self.stick.is_some()
    }

    /// Whether the player runs away from the camera: Back held without Forward.
    #[must_use]
    pub fn away(&self) -> bool {
        self.back && !self.forward && !self.mouse
    }

    /// Forward against back: `1`, `0` or `-1`.
    fn ahead(&self) -> i8 {
        i8::from(self.forward || self.mouse) - i8::from(self.back)
    }

    /// Right against left: `1`, `0` or `-1`.
    fn side(&self) -> i8 {
        i8::from(self.right) - i8::from(self.left)
    }

    /// Note one movement key's action: which of the four it holds.
    pub fn note(&mut self, id: pyreal_client_contract::actions::ActionId, down: bool) {
        use pyreal_client_contract::actions::movement as a;
        match id {
            a::MOVE_FORWARD => self.forward = down,
            a::MOVE_BACKWARD => self.back = down,
            a::TURN_LEFT | a::STRAFE_LEFT => self.left = down,
            a::TURN_RIGHT | a::STRAFE_RIGHT => self.right = down,
            _ => {}
        }
    }

    /// The heading, in degrees clockwise from north, a player moving with a camera looking along
    /// `camera_heading` faces, under camera-based movement; `None` with nothing held.
    ///
    /// Running the way the keys point, the player faces that way: forward is the camera's way,
    /// back toward the camera, left and right across it, and two together between. Stepping
    /// sideways instead, they face the camera's way, or away from it with Back held alone.
    /// A movement stick pushed with no key held runs the player the way it points, whichever.
    #[must_use]
    pub fn heading(&self, camera_heading: f32, sidestep: bool) -> Option<f32> {
        if !self.any() {
            return None;
        }
        if let Some((x, y)) = self.stick.filter(|_| self.ahead() == 0 && self.side() == 0) {
            let turn = pyreal_primitives::num::math::atan2f(x, y).to_degrees();
            return Some((camera_heading + turn).rem_euclid(360.0));
        }
        let turn = if sidestep {
            if self.away() {
                180.0
            } else {
                0.0
            }
        } else {
            let (f, r) = (f32::from(self.ahead()), f32::from(self.side()));
            if f == 0.0 && r == 0.0 {
                return None;
            }
            pyreal_primitives::num::math::atan2f(r, f).to_degrees()
        };
        Some((camera_heading + turn).rem_euclid(360.0))
    }
}

/// A step back: straight, or to one side as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepBack {
    Straight,
    Left,
    Right,
}

/// What the movement keys do while the orbit camera is in use, turned into the game's movement:
/// the keys held, what has been asked of the game for them, and the run/walk latch.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MovementKeys {
    pub held: HeldMovement,
    /// The game is running the player forward for the keys.
    running: bool,
    /// The sidestep (or, under character-based movement, the turn) each side's key asked for,
    /// left then right, while it is held.
    stepping: [Option<pyreal_client_contract::actions::ActionId>; 2],
    /// Walking rather than running: the run/walk key held, or a pad's walk toggled on.
    pub walking: bool,
    /// The mouse buttons: left, right.
    pub buttons: (bool, bool),
    /// The movement keys a movement stick stands in for under character-based movement, while it
    /// holds them: forward, back, left, right.
    stick_keys: [bool; 4],
    /// Which of those were pressed while a spell was cast, and so went the way the movement keys
    /// go then: their letting go goes the same way.
    stick_keys_held: [bool; 4],
    /// What a touch screen's stick has the player step ([`Self::step_back`]).
    stepped: Option<StepBack>,
    /// A spell is being cast.
    casting: bool,
    /// The player's facing is held where it is ([`Self::locked`]).
    locked: bool,
    /// While a spell is cast, the player turning themselves (the mouse with the right button
    /// held, or a look stick): the game's own turning key asked for on each side.
    cast_turning: [bool; 2],
    /// The mouse's part in that turn.
    cast_mouse: CastMouse,
    /// The turning keys held, left then right.
    turns: [bool; 2],
    /// The sidestep keys held, left then right.
    strafes: [bool; 2],
    /// What the game has been asked to keep doing while the facing is held under camera-based
    /// movement: forward, back, and a step to each side.
    sent: SentMovement,
    /// The game is moving or turning the player itself, toward something they use, fight or cast
    /// at ([`Self::set_moved_by_game`]).
    moved_by_game: bool,
    /// The camera is at the character's eyes ([`Self::set_first_person`]).
    first_person: bool,
}

/// The game's own movement asked for, held while its keys are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SentMovement {
    forward: bool,
    back: bool,
    sides: [bool; 2],
}

impl MovementKeys {
    /// Turn one action into what the game is asked for under `settings`.
    ///
    /// Everywhere, the run/walk key walks while it is held, as the game's own does. Under
    /// character-based movement the movement keys are the game's own, through a cast too (they are
    /// still noted, so the camera can turn with the player), except that the turning keys step
    /// sideways while the mouse steers the player. Under camera-based movement, while the player's
    /// facing is held ([`Self::locked`]: a spell being cast) the movement keys are the game's own
    /// with the turning keys stepping sideways: Forward walks ahead, Back backs up and the sides
    /// step, together as they are held, the player keeping the way they face. Otherwise, under
    /// camera-based movement:
    /// - running the way the keys point (the default), any of the four starts the player running
    ///   forward and the last let go stops them; which way they face is the keys' direction
    ///   against the camera ([`HeldMovement::heading`]), so sideways and back are run at the
    ///   running pace;
    /// - stepping sideways instead, Forward and Back both run forward (Back facing the camera),
    ///   and Left and Right step sideways, across the camera's view whichever way the player
    ///   faces: facing the camera, the steps are swapped, and a step held when the player turns
    ///   round is swapped then.
    #[must_use]
    pub fn convert(
        &mut self,
        e: pyreal_client_contract::actions::Action,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, ActionPhase};
        if e.id == a::TOGGLE_RUN_WALK {
            if e.phase == ActionPhase::Repeat {
                return Vec::new();
            }
            let was = self.is_walking();
            self.walking = e.is_start();
            return self.walk_change(was).into_iter().collect();
        }
        let movement = matches!(
            e.id,
            a::MOVE_FORWARD
                | a::MOVE_BACKWARD
                | a::TURN_LEFT
                | a::TURN_RIGHT
                | a::STRAFE_LEFT
                | a::STRAFE_RIGHT
        );
        if !movement {
            return vec![e];
        }
        if e.phase != ActionPhase::Repeat {
            match e.id {
                a::TURN_LEFT => self.turns[0] = e.is_start(),
                a::TURN_RIGHT => self.turns[1] = e.is_start(),
                a::STRAFE_LEFT => self.strafes[0] = e.is_start(),
                a::STRAFE_RIGHT => self.strafes[1] = e.is_start(),
                _ => {}
            }
        }
        let mut out = if settings.movement.by_character() {
            self.held.note(e.id, e.is_start());
            self.character_turn(e)
        } else if self.game_keys() {
            if e.phase != ActionPhase::Repeat {
                self.held.note(e.id, e.is_start());
            }
            self.send_held()
        } else {
            self.convert_camera(e, settings)
        };
        out.extend(self.relock(settings));
        out
    }

    /// Whether the player's facing is held against the view: from the moment a spell begins to be
    /// cast until it is over and, under camera-based movement, the movement keys held through it
    /// are let go, so that a key held from the cast on does not turn the player once it ends.
    /// Under character-based movement the turning keys still turn them.
    #[must_use]
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// A spell began or stopped being cast (`casting`), under `settings`: the player's facing is
    /// held from now, or no longer once the keys held through the cast are let go.
    #[must_use]
    pub fn set_casting(
        &mut self,
        casting: bool,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        self.casting = casting;
        self.relock(settings)
    }

    /// Whether the game is moving or turning the player itself this frame (`moved`): toward
    /// something they use, fight or cast at. True when that has just ended while the mouse steers
    /// the player under `settings`: the camera that went round with them is then to go on the
    /// rest of the way the body is still drawn turning ([`OrbitCamera::turn_on`]), so that the
    /// mouse steers on from where the game left them.
    pub fn set_moved_by_game(&mut self, moved: bool, settings: OrbitSettings) -> bool {
        let ended = self.moved_by_game && !moved;
        self.moved_by_game = moved;
        ended && settings.movement.by_character() && self.mouse_steers()
    }

    /// The heading, in degrees clockwise from north, the player is turned to face this frame under
    /// `settings`, with the camera looking along `camera_heading`; `None` leaves them facing as
    /// they do. Camera-based, they face the way the keys point against the camera; character-based,
    /// the camera's way while the mouse steers, unless the game is turning them itself (toward
    /// what they fight, use or cast at), which it is left to finish. While the facing is held
    /// ([`Self::locked`]) they are turned only by the mouse steering under character-based
    /// movement.
    #[must_use]
    pub fn facing(&self, settings: OrbitSettings, camera_heading: f32) -> Option<f32> {
        // While a spell is cast with the right button held, the player turns by the game's own
        // turning keys ([`Self::cast_mouse`]), not by being faced where the camera looks.
        if self.locked && self.buttons.1 {
            return None;
        }
        match settings.movement {
            MovementMode::Camera if self.locked => None,
            MovementMode::Camera => self.held.heading(camera_heading, settings.sidestep),
            MovementMode::Character | MovementMode::Classic => {
                (self.mouse_steers() && !self.moved_by_game).then_some(camera_heading)
            }
        }
    }

    /// Whether the player being turned to the view ([`Self::facing`], or at their `eyes`
    /// [`Self::first_person_facing`]) is their own doing: the mouse steering them under
    /// character-based movement, or at their eyes the view they just turned (`looked`). Under
    /// camera-based movement the movement keys held say so themselves.
    #[must_use]
    pub fn player_turns_by_view(&self, settings: OrbitSettings, eyes: bool, looked: bool) -> bool {
        (eyes && looked) || (settings.movement.by_character() && self.mouse_steers())
    }

    /// Whether the camera comes round behind a player the game turns itself (`moved_by_game`),
    /// the player being faced `face` this frame ([`Self::facing`]): as [`follows_behind`] has it.
    /// While the facing is held that includes the game turning the player to a spell's target, so
    /// the camera is behind them as they back up and step away from it, and they face on the
    /// camera's way when the keys are let go.
    #[must_use]
    pub fn camera_follows_game_turn(&self, face: Option<f32>, moved_by_game: bool) -> bool {
        follows_behind(
            face.is_some(),
            self.buttons.0 || self.buttons.1,
            moved_by_game,
        )
    }

    /// Whether any movement key is held.
    fn keys_held(&self) -> bool {
        self.held.forward
            || self.held.back
            || self.turns.iter().any(|t| *t)
            || self.strafes.iter().any(|t| *t)
    }

    /// Hold the facing, or let it go, as the cast and the keys have it, and turn what the keys
    /// ask of the game over to the new way of reading them.
    fn relock(&mut self, settings: OrbitSettings) -> Vec<pyreal_client_contract::actions::Action> {
        let was = self.game_keys();
        let by_character = settings.movement.by_character();
        self.locked = self.casting || (!by_character && self.locked && self.keys_held());
        if by_character {
            // The keys are the game's own through a cast as outside one.
            return Vec::new();
        }
        self.rekey(was, settings)
    }

    /// Whether the movement keys are read as the game's own under camera-based movement, the
    /// turning keys stepping sideways: while the facing is held, and at the character's eyes.
    fn game_keys(&self) -> bool {
        self.locked || self.first_person
    }

    /// The camera went to the character's eyes or came back out (`on`), under `settings`: under
    /// camera-based movement the keys held are read the other way from now. What the game is
    /// asked for.
    #[must_use]
    pub fn set_first_person(
        &mut self,
        on: bool,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        if on == self.first_person {
            return Vec::new();
        }
        let was = self.game_keys();
        self.first_person = on;
        if settings.movement.by_character() {
            return Vec::new();
        }
        self.rekey(was, settings)
    }

    /// The heading the player is turned to face this frame at the character's eyes, with the
    /// camera looking along `camera_heading`: always the camera's, so the character turns with
    /// the view, unless the facing is held for a spell, the game is turning them itself, or their
    /// own turn is carrying the camera round (`carried`, or a turning key under `settings`).
    #[must_use]
    pub fn first_person_facing(
        &self,
        settings: OrbitSettings,
        camera_heading: f32,
        carried: bool,
    ) -> Option<f32> {
        let held =
            self.locked || self.moved_by_game || carried || self.camera_turns_with_player(settings);
        (!held).then_some(camera_heading)
    }

    /// Turn what the keys ask of the game over to the way they are read now, from the game's own
    /// (`was`) or the camera's.
    fn rekey(
        &mut self,
        was: bool,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let lock = self.game_keys();
        if lock == was {
            return Vec::new();
        }
        let mut out = Vec::new();
        if lock {
            // What camera-based movement had asked for ends; the keys held go on as the game's.
            if self.running {
                self.running = false;
                if self.held.forward || self.held.mouse {
                    // Forward goes on as it was, now along the way the player faces.
                    self.sent.forward = true;
                } else {
                    out.push(Action::end(a::MOVE_FORWARD));
                }
            }
            for side in 0..2 {
                if let Some(id) = self.stepping[side].take() {
                    out.push(Action::end(id));
                }
            }
            out.extend(self.send_held());
        } else {
            // What was asked for ends, and camera-based movement takes over the keys still held
            // (none after a cast, but perhaps both mouse buttons) and the mouse's run.
            let held = std::mem::take(&mut self.held);
            let turns = std::mem::take(&mut self.turns);
            let strafes = std::mem::take(&mut self.strafes);
            out.extend(self.send_held());
            self.held = held;
            self.turns = turns;
            self.strafes = strafes;
            out.extend(self.run_for_held(!settings.sidestep));
        }
        out
    }

    /// Bring what the game is asked for in line with the keys held, read as the game's own
    /// movement with the turning keys stepping sideways: Forward (or both mouse buttons) walks
    /// ahead, Back backs up, and each side steps.
    fn send_held(&mut self) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let want = SentMovement {
            forward: self.held.forward || self.held.mouse,
            back: self.held.back,
            sides: [
                self.turns[0] || self.strafes[0],
                self.turns[1] || self.strafes[1],
            ],
        };
        let mut out = Vec::new();
        let mut change = |was: &mut bool, now: bool, id| {
            if *was != now {
                *was = now;
                out.push(if now {
                    Action::begin(id)
                } else {
                    Action::end(id)
                });
            }
        };
        change(&mut self.sent.forward, want.forward, a::MOVE_FORWARD);
        change(&mut self.sent.back, want.back, a::MOVE_BACKWARD);
        change(&mut self.sent.sides[0], want.sides[0], a::STRAFE_LEFT);
        change(&mut self.sent.sides[1], want.sides[1], a::STRAFE_RIGHT);
        out
    }

    /// One movement key under camera-based movement, read under `settings`.
    fn convert_camera(
        &mut self,
        e: pyreal_client_contract::actions::Action,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action, ActionPhase};
        if e.phase == ActionPhase::Repeat {
            return Vec::new();
        }
        let was_away = self.held.away();
        self.held.note(e.id, e.is_start());
        let mut out = self.run_for_held(!settings.sidestep);
        if !settings.sidestep {
            return out;
        }
        let side = match e.id {
            a::TURN_LEFT | a::STRAFE_LEFT => Some(0),
            a::TURN_RIGHT | a::STRAFE_RIGHT => Some(1),
            _ => None,
        };
        let away = self.held.away();
        let step = |side: usize| match (side, away) {
            (0, false) | (1, true) => a::STRAFE_LEFT,
            _ => a::STRAFE_RIGHT,
        };
        if let Some(side) = side {
            if e.is_start() {
                let id = step(side);
                self.stepping[side] = Some(id);
                out.push(Action::begin(id));
            } else if let Some(id) = self.stepping[side].take() {
                out.push(Action::end(id));
            }
        } else if was_away != away {
            // Turned round with a step held: it goes on across the camera's view.
            for side in 0..2 {
                if let Some(old) = self.stepping[side] {
                    let new = step(side);
                    if new != old {
                        out.push(Action::end(old));
                        out.push(Action::begin(new));
                        self.stepping[side] = Some(new);
                    }
                }
            }
        }
        out
    }

    /// Whether the player is turning themselves while a spell is cast.
    #[must_use]
    pub fn casting_turn(&self) -> bool {
        self.cast_turning.iter().any(|t| *t)
    }

    /// Whether the mouse, moved sideways, turns the player now: a spell being cast with the right
    /// button held. (The camera then turns with the player instead of with the mouse.)
    #[must_use]
    pub fn mouse_turns_player(&self) -> bool {
        self.locked && self.buttons.1 && !self.buttons.0
    }

    /// While a spell is cast, the player turned by `push` (from -1, all the way left, to 1, all the
    /// way right): pushed past [`STICK_ENGAGE`] the game's own turning key on that side is held,
    /// a fresh press of the game's turn, so the player turns as a turning key turns them with the
    /// camera following, and keeps the way they come to face. Outside a cast, or let go, any turn
    /// held ends. What the game is asked for.
    #[must_use]
    pub fn cast_turn(&mut self, push: f32) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let want = if self.locked {
            [push <= -STICK_ENGAGE, push >= STICK_ENGAGE]
        } else {
            [false; 2]
        };
        let mut out = Vec::new();
        for (side, id) in [a::TURN_LEFT, a::TURN_RIGHT].into_iter().enumerate() {
            if want[side] != self.cast_turning[side] {
                self.cast_turning[side] = want[side];
                out.push(if want[side] {
                    Action::begin(id)
                } else {
                    Action::end(id)
                });
            }
        }
        out
    }

    /// One frame, `dt` seconds long, of the mouse moved `dx` across while it turns the player
    /// ([`Self::mouse_turns_player`]): the mouse's pace across, over the last few hundredths of a
    /// second whatever the frame rate, turns them that way while it is above
    /// [`MOUSE_TURN_RATE`]; the turn is kept [`MOUSE_TURN_KEEP`] seconds after the pace drops, and
    /// ends then, or when the button is let go.
    #[must_use]
    pub fn cast_mouse(&mut self, dx: f32, dt: f32) -> Vec<pyreal_client_contract::actions::Action> {
        if !self.mouse_turns_player() {
            // The mouse let go of the turn it was making; a stick's is its own.
            if std::mem::take(&mut self.cast_mouse) == CastMouse::default() {
                return Vec::new();
            }
            return self.cast_turn(0.0);
        }
        let m = &mut self.cast_mouse;
        // The movement over the last moments, fading with time rather than with frames.
        m.moved =
            m.moved * pyreal_primitives::num::math::expf(-dt.max(0.0) / MOUSE_TURN_WINDOW) + dx;
        let pace = m.moved / MOUSE_TURN_WINDOW;
        if pace.abs() >= MOUSE_TURN_RATE {
            m.way = pace.signum();
            m.keep = MOUSE_TURN_KEEP;
        } else if m.keep > 0.0 {
            m.keep -= dt;
        } else {
            m.way = 0.0;
        }
        let way = m.way;
        self.cast_turn(way)
    }

    /// Whether the mouse steers the player, facing them where the camera looks: the right button
    /// held, or both.
    #[must_use]
    pub fn mouse_steers(&self) -> bool {
        self.buttons.1 || self.held.mouse
    }

    /// Whether, under `settings`, the player turning carries the orbit camera round with them:
    /// while a spell is cast and the player turns themselves ([`Self::cast_turn`]); while the
    /// mouse steers the player under character-based movement and the game turns them itself,
    /// so that the camera is still behind them when the game is done and the mouse steers on
    /// from where the game left them; otherwise under character-based movement, with a turning
    /// key held (or a movement stick pushed across), unless the mouse steers the player (the keys
    /// then step sideways) or the left button holds the camera where the pointer put it. A
    /// sidestep key turns no one, and leaves the camera where it is.
    #[must_use]
    pub fn camera_turns_with_player(&self, settings: OrbitSettings) -> bool {
        if self.casting_turn() {
            return true;
        }
        if settings.movement.by_character() && self.mouse_steers() && self.moved_by_game {
            return true;
        }
        let turning = self.turns.iter().any(|t| *t) || self.stick_keys[2] || self.stick_keys[3];
        settings.movement.by_character() && !self.mouse_steers() && !self.buttons.0 && turning
    }

    /// Whether, under `settings`, the player moving ahead (`ahead`: the game moving them forward,
    /// straight or with a step to the side, walking or running, by a movement key, the run lock
    /// or a stick) brings the orbit camera round behind them: under character-based movement,
    /// unless a mouse button holds the camera or the look stick (`look`, as
    /// [`OrbitCamera::stick`] has it) is pushed. Both buttons run the player ahead facing where
    /// it looks, so it is behind them already. Backing up and stepping sideways alone leave it
    /// where it is.
    #[must_use]
    pub fn camera_comes_behind_moving_ahead(
        &self,
        settings: OrbitSettings,
        ahead: bool,
        look: (f32, f32),
    ) -> bool {
        settings.movement.by_character()
            && ahead
            && !self.buttons.0
            && !self.buttons.1
            && look == (0.0, 0.0)
    }

    /// One movement key under character-based movement: the game's own, except that while the
    /// mouse steers the player the turning keys step sideways instead, the mouse having the
    /// turning.
    fn character_turn(
        &mut self,
        e: pyreal_client_contract::actions::Action,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let side = match e.id {
            a::TURN_LEFT => 0,
            a::TURN_RIGHT => 1,
            _ => return vec![e],
        };
        if e.is_start() && self.stepping[side].is_none() {
            self.stepping[side] = Some(self.character_side(side));
        }
        let id = self.stepping[side].unwrap_or(e.id);
        if !e.is_start() {
            self.stepping[side] = None;
        }
        vec![Action { id, ..e }]
    }

    /// What a turning key held on `side` (left `0`, right `1`) asks of the game under
    /// character-based movement: a turn, or a sidestep while the mouse steers.
    fn character_side(&self, side: usize) -> pyreal_client_contract::actions::ActionId {
        use pyreal_client_contract::actions::movement as a;
        match (side, self.mouse_steers()) {
            (0, false) => a::TURN_LEFT,
            (0, true) => a::STRAFE_LEFT,
            (_, false) => a::TURN_RIGHT,
            (_, true) => a::STRAFE_RIGHT,
        }
    }

    /// The mouse began or stopped steering the player under `settings`: under character-based
    /// movement a turning key held then goes on as a sidestep, or as a turn again.
    #[must_use]
    pub fn steering_changed(
        &mut self,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::Action;
        let mut out = Vec::new();
        if !settings.movement.by_character() {
            return out;
        }
        for side in 0..2 {
            if let Some(old) = self.stepping[side] {
                let new = self.character_side(side);
                if new != old {
                    out.push(Action::end(old));
                    out.push(Action::begin(new));
                    self.stepping[side] = Some(new);
                }
            }
        }
        out
    }

    /// Both mouse buttons held together (`on`) or not: the player runs forward where the camera
    /// looks while they are. What the game is asked for, under either movement.
    #[must_use]
    pub fn mouse_run(
        &mut self,
        on: bool,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        if self.held.mouse == on {
            return Vec::new();
        }
        self.held.mouse = on;
        if settings.movement == MovementMode::Camera && self.game_keys() {
            return self.send_held();
        }
        if settings.movement.by_character() {
            // The movement keys are the game's own here: the mouse's run starts and stops on its
            // own, and does not stop a run Forward is holding.
            return if on {
                vec![Action::begin(a::MOVE_FORWARD)]
            } else if self.held.forward {
                Vec::new()
            } else {
                vec![Action::end(a::MOVE_FORWARD)]
            };
        }
        self.run_for_held(!settings.sidestep)
    }

    /// Whether the player walks: the run/walk key has them walking.
    #[must_use]
    pub fn is_walking(&self) -> bool {
        self.walking
    }

    /// Switch between walking and running, as a pad's walk button does: what the game is asked for.
    #[must_use]
    pub fn toggle_walk(&mut self) -> Option<pyreal_client_contract::actions::Action> {
        let was = self.is_walking();
        self.walking = !was;
        self.walk_change(was)
    }

    /// What the game is asked for when walking changed from `was`.
    fn walk_change(&self, was: bool) -> Option<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let now = self.is_walking();
        (now != was).then(|| {
            if now {
                Action::begin(a::TOGGLE_RUN_WALK)
            } else {
                Action::end(a::TOGGLE_RUN_WALK)
            }
        })
    }

    /// A movement stick as it is pushed now: right and ahead, each from -1 to 1, `None` when it
    /// is let go. What the game is asked for under `settings`.
    ///
    /// Under camera-based movement the player runs the way the stick points against the camera
    /// ([`HeldMovement::heading`]) for as long as it is pushed. Under character-based movement it
    /// stands in for the movement keys: pushed ahead or back past [`STICK_ENGAGE`] it holds
    /// Forward or Back, and pushed sideways it holds the turning keys. Either way the player goes
    /// at once at their pace, running, or walking while the run/walk key has them walking.
    #[must_use]
    pub fn stick(
        &mut self,
        stick: Option<(f32, f32)>,
        settings: OrbitSettings,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let mut out = Vec::new();
        // While a spell is cast the stick stands in for the movement keys under either movement,
        // and goes the way they go then; and so at the character's eyes.
        let locked = self.game_keys();
        let want = match (settings.movement, stick) {
            (m, Some((x, y))) if m.by_character() || locked => [
                y >= STICK_ENGAGE,
                y <= -STICK_ENGAGE,
                x <= -STICK_ENGAGE,
                x >= STICK_ENGAGE,
            ],
            _ => [false; 4],
        };
        for (i, id) in [
            a::MOVE_FORWARD,
            a::MOVE_BACKWARD,
            a::TURN_LEFT,
            a::TURN_RIGHT,
        ]
        .into_iter()
        .enumerate()
        {
            if want[i] != self.stick_keys[i] {
                self.stick_keys[i] = want[i];
                let as_keys = if want[i] {
                    locked
                } else {
                    self.stick_keys_held[i]
                };
                self.stick_keys_held[i] = want[i] && locked;
                let e = if want[i] {
                    Action::begin(id)
                } else {
                    Action::end(id)
                };
                if as_keys {
                    out.extend(self.convert(e, settings));
                } else {
                    self.held.note(id, want[i]);
                    out.push(e);
                }
            }
        }
        let pushed = stick.filter(|_| settings.movement == MovementMode::Camera && !locked);
        if pushed != self.held.stick {
            self.held.stick = pushed;
            out.extend(self.run_for_held(!settings.sidestep));
        }
        out
    }

    /// Have the player step back, and aside, by the game's own keys, or let go of them: a touch
    /// screen's stick pulled back, or pushed to the side in a fight. They are asked of the game as
    /// they are, apart from the movement keys, whose reading changes as a spell begins and ends: so
    /// what began under one reading always ends under another. What the game is asked for.
    #[must_use]
    pub fn step_back(
        &mut self,
        step: Option<StepBack>,
    ) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let keys = |s: Option<StepBack>| match s {
            None => [None, None],
            Some(StepBack::Straight) => [Some(a::MOVE_BACKWARD), None],
            Some(StepBack::Left) => [Some(a::MOVE_BACKWARD), Some(a::STRAFE_LEFT)],
            Some(StepBack::Right) => [Some(a::MOVE_BACKWARD), Some(a::STRAFE_RIGHT)],
        };
        let was = keys(std::mem::replace(&mut self.stepped, step));
        let now = keys(step);
        let mut out = Vec::new();
        for (was, now) in was.into_iter().zip(now) {
            if was != now {
                out.extend(was.map(Action::end));
                out.extend(now.map(Action::begin));
            }
        }
        out
    }

    /// Start or stop the forward run as what is held asks: with `any_key`, any of them runs;
    /// otherwise only Forward, Back and the mouse do.
    fn run_for_held(&mut self, any_key: bool) -> Vec<pyreal_client_contract::actions::Action> {
        use pyreal_client_contract::actions::{movement as a, Action};
        let h = self.held;
        let want = if any_key {
            h.any()
        } else {
            h.forward || h.back || h.mouse || h.stick.is_some()
        };
        if want == self.running {
            return Vec::new();
        }
        self.running = want;
        vec![if want {
            Action::begin(a::MOVE_FORWARD)
        } else {
            Action::end(a::MOVE_FORWARD)
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::actions::movement as a;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// The camera's eye and the player's pivot, both in the player's cell space.
    fn eye_and_pivot(c: &crate::character::Character) -> (Vec3, Vec3) {
        let body = c.position();
        let eye = pyreal_physics::math::pos_localtoglobal(&body, &c.camera.viewer, Vec3::ZERO);
        (eye, OrbitCamera::pivot(body.frame.origin))
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn on_a_body_it_stands_behind_the_player_at_its_distance_and_leaves_the_games_camera_alone() {
        use pyreal_physics::math::V3 as _;
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let tick = |c: &mut crate::character::Character, n: u32| {
            for i in 0..n {
                c.update_camera(
                    crate::camera::CameraInput::default(),
                    pyreal_primitives::LocalTime(10.0 + f64::from(i) / 30.0),
                    1.0 / 30.0,
                );
            }
        };
        tick(&mut c, 3);
        let game_offset = c.camera.manager.viewer_offset;
        c.camera.orbit_active = true;
        tick(&mut c, 3);
        let (eye, pivot) = eye_and_pivot(&c);
        let away = eye.sub(pivot);
        assert!(
            (away.mag2().sqrt() - DEFAULT_DISTANCE).abs() < 0.5,
            "at its distance on open ground: {away:?}"
        );
        let facing = c.camera.orbit.movement_heading(false).to_radians();
        let ahead = Vec3::new(
            pyreal_primitives::num::math::sinf(facing),
            pyreal_primitives::num::math::cosf(facing),
            0.0,
        );
        assert!(away.dot(ahead) < 0.0, "behind the player");
        assert_eq!(
            c.camera.manager.viewer_offset, game_offset,
            "the game's camera is left as it was"
        );
        // Held, the front view stands it in front.
        c.camera.orbit.front_view = true;
        tick(&mut c, 1);
        let (eye, pivot) = eye_and_pivot(&c);
        assert!(eye.sub(pivot).dot(ahead) > 0.0, "in front of the player");
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn on_a_body_the_game_turns_it_comes_round_behind_unless_the_look_keys_turn_it() {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        let frames = |c: &mut crate::character::Character, n: u32, input| {
            for i in 0..n {
                c.update_camera(
                    input,
                    pyreal_primitives::LocalTime(10.0 + f64::from(i) / 60.0),
                    1.0 / 60.0,
                );
            }
        };
        frames(&mut c, 2, crate::camera::CameraInput::default());
        let set_behind = c.camera.orbit.yaw;
        // The game turns the player a quarter round.
        let heading = pyreal_animation::frame::get_heading(&c.position().frame) + 90.0;
        c.face_heading(heading);
        let behind_now = yaw_of_heading(heading);
        // Without the game turning them, the camera stays where it was.
        frames(&mut c, 60, crate::camera::CameraInput::default());
        assert!((c.camera.orbit.yaw - set_behind).abs() < 1e-4);
        // The game turning them: round behind.
        c.camera.orbit.follow_behind = true;
        frames(&mut c, 240, crate::camera::CameraInput::default());
        assert!(
            wrap(c.camera.orbit.yaw - behind_now).abs() < 0.01,
            "behind them"
        );
        // A look key held that frame turns it the player's way instead.
        let before = c.camera.orbit.yaw;
        let left = crate::camera::CameraInput {
            look_left: true,
            ..crate::camera::CameraInput::default()
        };
        frames(&mut c, 30, left);
        assert!(
            wrap(c.camera.orbit.yaw - before) > 0.5,
            "turned by the key: {before} to {}",
            c.camera.orbit.yaw
        );
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn after_a_quick_turn_of_the_game_s_it_goes_on_round_until_directly_behind() {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        let mut t = 10.0;
        let mut frames = |c: &mut crate::character::Character, n: u32| {
            for _ in 0..n {
                c.update_camera(
                    crate::camera::CameraInput::default(),
                    pyreal_primitives::LocalTime(t),
                    1.0 / 60.0,
                );
                t += 1.0 / 60.0;
            }
        };
        frames(&mut c, 2);
        // The game turns the player a quarter round to face what they fight, over a tenth of a
        // second, then the turn is over.
        let heading = pyreal_animation::frame::get_heading(&c.position().frame) + 90.0;
        c.face_heading(heading);
        c.camera.orbit.follow_behind = true;
        frames(&mut c, 6);
        c.camera.orbit.follow_behind = false;
        frames(&mut c, 300);
        assert!(
            wrap(c.camera.orbit.yaw - yaw_of_heading(heading)).abs() < 0.01,
            "directly behind them: {} against {}",
            c.camera.orbit.yaw,
            yaw_of_heading(heading)
        );
    }

    /// How a player running up a hillside south of Holtburg sees it: the orbit camera's tilt
    /// standing at the foot of the slope, its tilt at the end of the run, the rise of the ground
    /// under the player along the way they face at that moment (all in degrees), and its tilt
    /// four seconds after they let go of the run there. `align` is `Camera.AlignToSlope`.
    fn uphill_run(align: bool) -> (f32, f32, f32, f32) {
        use pyreal_physics::math::V3 as _;
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        // A slope rising northward at about 22 degrees, level across.
        let mut c = crate::character::Character::new(&store, &region, 0xA9B2, (108.0, 24.0))
            .expect("a body");
        c.camera.orbit_active = true;
        c.camera.set_align_to_slope_preference(align);
        // Not due north: the game's camera leans only for a body moving off the world's axes.
        c.face_heading(10.0);
        let mut t = 10.0;
        let mut frames = |c: &mut crate::character::Character, n: u32| {
            for _ in 0..n {
                t += 1.0 / 60.0;
                c.update(pyreal_primitives::LocalTime(t));
                c.update_camera(
                    crate::camera::CameraInput::default(),
                    pyreal_primitives::LocalTime(t),
                    1.0 / 60.0,
                );
            }
        };
        let tilt = |c: &crate::character::Character| {
            FreeCamera::from_frame(&c.camera.viewer.frame)
                .pitch
                .to_degrees()
        };
        frames(&mut c, 60);
        let standing = tilt(&c);
        c.input.forward = true;
        c.input.run = true;
        frames(&mut c, 90);
        let running = tilt(&c);
        let rise = {
            let o = c.world.get(c.handle).expect("the body");
            let n = o.contact_plane.normal;
            assert!(o.transient_state.in_contact(), "on the ground");
            let ahead = pyreal_physics::math::get_vector_heading(&o.position.frame);
            let mut laid = ahead.sub(n.mul(ahead.dot(n)));
            assert!(!laid.normalize_check_small());
            pyreal_primitives::num::math::asinf(laid.z).to_degrees()
        };
        c.input.forward = false;
        c.input.run = false;
        // The body slows to a stop over a second.
        frames(&mut c, 240);
        (standing, running, rise, tilt(&c))
    }

    /// With Align Camera to Slope on, the camera behind a player running up a hill leans with the
    /// ground as the game's camera does: it looks up the slope by the ground's rise along the way
    /// they run, and comes back level once they stop. Off, it looks as it does on level ground.
    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn running_up_a_hill_it_leans_with_the_ground_when_align_to_slope_is_on() {
        let level = DEFAULT_PITCH.to_degrees();
        let (standing, running, rise, stopped) = uphill_run(true);
        assert!(rise > 15.0, "a steep hill: {rise}");
        assert!(
            (standing - level).abs() < 0.01,
            "standing, level: {standing}"
        );
        assert!(
            (running - (level + rise)).abs() < 1.0,
            "running, leaned up the slope by its rise of {rise}: {running}"
        );
        assert!(
            (stopped - level).abs() < 0.5,
            "stopped, level again: {stopped}"
        );
        let (_, running, _, _) = uphill_run(false);
        assert!(
            (running - level).abs() < 0.01,
            "with the option off it does not lean: {running}"
        );
    }

    /// A body on the default landblock under the orbit camera with `settings`, at rest, and the
    /// time it is at.
    fn settled_body(settings: OrbitSettings) -> (crate::character::Character, f64) {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = true;
        c.camera.orbit.apply_settings(settings);
        let mut t = 10.0;
        frames_of(&mut c, &mut t, 60, crate::camera::CameraInput::default());
        (c, t)
    }

    /// `n` frames of it at 144 a second with the look keys `look` held.
    fn frames_of(
        c: &mut crate::character::Character,
        t: &mut f64,
        n: usize,
        look: crate::camera::CameraInput,
    ) {
        for _ in 0..n {
            *t += 1.0 / 144.0;
            c.update(pyreal_primitives::LocalTime(*t));
            c.update_camera(look, pyreal_primitives::LocalTime(*t), 1.0 / 144.0);
        }
    }

    /// The point it looks at for the body where it is drawn, and the point it is shown looking at.
    fn looks(c: &crate::character::Character) -> (Vec3, Vec3) {
        let (o, off) = (c.position().frame.origin, c.drawn_offset());
        let own = OrbitCamera::pivot(Vec3::new(o.x + off.x, o.y + off.y, o.z + off.z));
        (own, c.camera.orbit.shown_pivot(own))
    }

    /// How far round from directly behind the body the camera stands, in degrees.
    fn round_from_behind(c: &crate::character::Character) -> f32 {
        let drawn = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
        (c.camera.orbit.movement_heading(false) - drawn + 540.0).rem_euclid(360.0) - 180.0
    }

    /// The settings the original game's camera answers to.
    fn as_the_original() -> OrbitSettings {
        OrbitSettings::defaults(MovementMode::Classic)
    }

    #[test]
    fn classic_starts_it_as_far_off_as_the_original_s_and_the_other_modes_at_their_own() {
        let at = |c: &OrbitCamera, (d, p): (f32, f32)| near(c.distance, d) && near(c.pitch, p);
        let [classic, character, camera] = MovementMode::ALL.map(OrbitSettings::defaults);
        let own = (DEFAULT_DISTANCE, DEFAULT_PITCH);
        let original = (ORIGINAL_DISTANCE, DEFAULT_PITCH);
        let mut c = OrbitCamera::default();
        assert!(at(&c, own));
        c.apply_settings(classic);
        assert!(at(&c, original));
        c.zoom(-2.0);
        c.apply_settings(classic);
        assert!(near(c.distance, ORIGINAL_DISTANCE + 2.0), "zoomed by hand");
        c.reset_view();
        assert!(at(&c, original), "Reset View");
        c.apply_settings(character);
        assert!(at(&c, own));
        c.zoom(-2.0);
        c.apply_settings(camera);
        assert!(near(c.distance, DEFAULT_DISTANCE + 2.0), "zoomed by hand");
    }

    /// With the character raised on the screen, at the default field of view.
    #[test]
    fn the_view_starts_facing_down_as_far_as_the_original_s() {
        use pyreal_client_contract::camera::{fov_y_from_preference, DEFAULT_FOV_DEGREES};
        for (w, h) in [(1920.0, 1080.0), (1728.0, 1117.0), (1512.0, 982.0)] {
            let fov_y = fov_y_from_preference(DEFAULT_FOV_DEGREES.to_radians(), w / h);
            for movement in MovementMode::ALL {
                let mut c = OrbitCamera::default();
                c.apply_settings(OrbitSettings::defaults(movement));
                c.reset_view();
                let drawn = FreeCamera::new(Vec3::ZERO, 0.0, c.pitch).lifted(VIEW_LIFT, fov_y);
                let off = (drawn.pitch - ORIGINAL_PITCH).to_degrees();
                assert!(
                    off.abs() < 0.6,
                    "{movement:?} at {w}x{h}: {off} degrees off"
                );
            }
        }
    }

    #[test]
    fn a_zoom_is_told_once_for_the_settings_to_keep_and_a_distance_they_set_is_gone_to() {
        let mut kept = OrbitSettings::defaults(MovementMode::Character);
        let mut c = OrbitCamera::default();
        c.apply_settings(kept);
        assert_eq!(c.take_zoomed(), None);
        c.zoom(-2.0);
        kept.distance = c.take_zoomed().expect("zoomed out");
        assert!(near(kept.distance, DEFAULT_DISTANCE + 2.0));
        assert_eq!(c.take_zoomed(), None, "told once");
        // A notch before the settings come back with the last one is not lost.
        c.zoom(-1.0);
        c.apply_settings(kept);
        assert!(near(c.distance, DEFAULT_DISTANCE + 3.0));
        kept.distance = c.take_zoomed().expect("the last notch");
        // Another camera, put in the world later, starts there.
        let mut later = OrbitCamera::default();
        later.apply_settings(kept);
        assert!(near(later.distance, DEFAULT_DISTANCE + 3.0));
        // At the character's eyes there is nothing to keep, and a distance set brings it out.
        c.set_first_person(true);
        assert_eq!(c.take_zoomed(), None);
        kept.distance = 5.0;
        c.apply_settings(kept);
        assert!(!c.first_person && near(c.distance, 5.0));
        c.reset_view();
        assert_eq!(c.take_zoomed(), Some(DEFAULT_DISTANCE), "Reset View");
    }

    /// The original's Rotate Left and Rotate Up move its camera left and up, so that the view turns
    /// right and down, where the look keys here turn the view the way they are named.
    #[test]
    fn the_original_s_rotate_keys_turn_the_view_the_other_way_from_the_look_keys_of_their_name() {
        use crate::camera::{
            vector_heading, vector_pitch, CameraManager, CameraState, CameraTick,
            GAMEPLAY_CAMERA_SCALE,
        };
        let tick = |now| CameraTick {
            now,
            fps: 60.0,
            mouse_turning: false,
            player_heading: None,
        };
        let turn = |a: f32, b: f32| (b - a + 540.0).rem_euclid(360.0) - 180.0;
        // How far the view goes clockwise and up, in degrees, over a few frames of a key held.
        let original = |work: &dyn Fn(&mut CameraState, &mut CameraManager, CameraTick)| {
            let mut cm = CameraManager::new();
            let mut set = CameraState::new(&mut cm, pyreal_primitives::ObjectId(1), tick(1.0));
            set.set_scale(&mut cm, GAMEPLAY_CAMERA_SCALE);
            let was = cm.viewer_offset;
            for frame in 1..5 {
                work(&mut set, &mut cm, tick(1.0 + f64::from(frame) / 60.0));
            }
            let now = cm.viewer_offset;
            (
                turn(vector_heading(was), vector_heading(now)),
                vector_pitch(was) - vector_pitch(now),
            )
        };
        let ours = |left, right, up, down| {
            let mut c = OrbitCamera {
                settings: OrbitSettings::defaults(MovementMode::Classic),
                ..OrbitCamera::default()
            };
            let (yaw, pitch) = (c.yaw, c.pitch);
            c.turn_held(left, right, up, down, 0.05);
            (
                turn(c.yaw.to_degrees(), yaw.to_degrees()),
                (c.pitch - pitch).to_degrees(),
            )
        };
        let left = original(&|s, cm, t| s.rotate(cm, true, true, 1.0, true, t));
        let right = original(&|s, cm, t| s.rotate(cm, false, true, 1.0, true, t));
        let raised = original(&|s, cm, t| s.raise(cm, true, 1.0, t));
        let lowered = original(&|s, cm, t| s.lower(cm, true, 1.0, t));
        assert!(left.0 > 5.0 && right.0 < -5.0, "{left:?} {right:?}");
        assert!(raised.1 < -5.0 && lowered.1 > 5.0, "{raised:?} {lowered:?}");
        assert!(ours(true, false, false, false).0 < -5.0);
        assert!(ours(false, true, false, false).0 > 5.0);
        assert!(ours(false, false, true, false).1 > 5.0);
        assert!(ours(false, false, false, true).1 < -5.0);
    }

    /// The limits are the ones the original's own camera stops at when its keys tilt it.
    #[test]
    fn classic_s_tilt_limits_and_height_are_the_original_camera_s() {
        use crate::camera::{CameraManager, CameraState, CameraTick, GAMEPLAY_CAMERA_SCALE};
        use pyreal_primitives::frame::V3 as _;
        let tick = |now| CameraTick {
            now,
            fps: 600.0,
            mouse_turning: false,
            player_heading: None,
        };
        let classic = OrbitSettings::defaults(MovementMode::Classic);
        let mut cm = CameraManager::new();
        let mut set = CameraState::new(&mut cm, pyreal_primitives::ObjectId(1), tick(1.0));
        set.set_scale(&mut cm, GAMEPLAY_CAMERA_SCALE);
        assert!(near(
            crate::orbit::PIVOT_HEIGHT + classic.height,
            cm.pivot_offset.z
        ));
        assert!((cm.viewer_offset.mag2().sqrt() - classic.distance).abs() < 1e-4);
        let tilt = |cm: &CameraManager| -crate::camera::vector_pitch(cm.viewer_offset).to_radians();
        assert!((tilt(&cm) - ORIGINAL_PITCH).abs() < 1e-3);
        // Swung a small step at a time until it goes no further.
        let mut now = 1.0;
        for _ in 0..4000 {
            now += 1.0 / 600.0;
            set.lower(&mut cm, true, 0.02, tick(now));
        }
        let highest = tilt(&cm);
        assert!((highest - classic.pitch_max).abs() < 0.005, "{highest}");
        for _ in 0..8000 {
            now += 1.0 / 600.0;
            set.raise(&mut cm, true, 0.02, tick(now));
        }
        let lowest = tilt(&cm);
        assert!(
            lowest <= classic.pitch_min && lowest > -std::f32::consts::FRAC_PI_2 - 1e-3,
            "{lowest}"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn classic_s_look_keys_turn_it_at_the_original_s_speed_and_at_the_eyes_at_the_body_s() {
        for (run, eyes, about) in [
            (false, false, 320.0),
            (true, false, 320.0),
            (false, true, 85.9),
            (true, true, 128.9),
        ] {
            let (mut c, mut t) = settled_body(as_the_original());
            c.camera.orbit.set_first_person(eyes);
            c.input.run = run;
            frames_of(&mut c, &mut t, 60, crate::camera::CameraInput::default());
            let heading = |c: &crate::character::Character| c.camera.orbit.movement_heading(false);
            // Short of half a turn, so that the way round is not in doubt.
            let around = |a: f32, b: f32| ((b - a + 540.0).rem_euclid(360.0) - 180.0).abs();
            let look = crate::camera::CameraInput {
                look_left: true,
                ..Default::default()
            };
            let was = heading(&c);
            frames_of(&mut c, &mut t, 36, look);
            let camera = around(was, heading(&c)) * 4.0;
            frames_of(&mut c, &mut t, 60, crate::camera::CameraInput::default());
            c.input.turn_right = true;
            frames_of(&mut c, &mut t, 60, crate::camera::CameraInput::default());
            let was = pyreal_animation::frame::get_heading(&c.position().frame);
            frames_of(&mut c, &mut t, 144, crate::camera::CameraInput::default());
            let body = around(
                was,
                pyreal_animation::frame::get_heading(&c.position().frame),
            );
            assert!(
                (camera - about).abs() < 0.5,
                "run {run}, eyes {eyes}: {camera}"
            );
            // The body turns on its ticks, so a second can hold one more or less of them.
            assert!(
                !eyes || (camera - body).abs() < 5.0,
                "run {run}: {camera} {body}"
            );
        }
    }

    /// How far the view is behind where the mouse asks it to be, in degrees, after a second of the
    /// mouse moved across at `pace` units a frame, 60 frames a second, and a third of a second after
    /// it stops: behind the way the body faces when the mouse turns it (`steers`), or behind where
    /// it was sent round to; and how fast that turned. `None` is the original game's own camera.
    fn view_behind_the_mouse(
        movement: Option<MovementMode>,
        steers: bool,
        run: bool,
        pace: i32,
    ) -> (f32, f32, f32) {
        use crate::camera::CameraTurn;
        let (mut c, mut t) = settled_body(OrbitSettings::defaults(movement.unwrap_or_default()));
        c.camera.orbit_active = movement.is_some();
        c.drawn_between_ticks = movement.is_some();
        c.camera.orbit.steers = steers;
        c.camera.prefs.use_mouse_turning = steers;
        c.camera.set_align_to_slope_preference(false);
        c.input.run = run;
        let mut asked = 0.0;
        let mut turned = 0.0;
        let mut frames = |c: &mut crate::character::Character, n: usize, pace: i32| {
            let mut view = 0.0;
            for _ in 0..n {
                t += 1.0 / 60.0;
                let now = pyreal_primitives::LocalTime(t);
                if pace != 0 || steers {
                    c.camera.mouse_look(pace, 0, now);
                }
                if movement.is_some() {
                    if steers {
                        c.face_heading(c.camera.orbit.movement_heading(false));
                    }
                } else {
                    match c.camera.take_turn().0 {
                        Some(CameraTurn::MovePlayer { command, extent }) => {
                            c.camera_turn_motion(pyreal_animation::MotionCommand(command), extent);
                        }
                        Some(CameraTurn::StopDrift) => c.stop_drift(),
                        _ => {}
                    }
                }
                c.update(now);
                c.update_camera(crate::camera::CameraInput::default(), now, 1.0 / 60.0);
                let body =
                    pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
                let was = asked;
                asked = if steers {
                    body
                } else if movement.is_some() {
                    c.camera.orbit.movement_heading(false)
                } else {
                    let o = c.camera.manager.viewer_offset;
                    body + pyreal_primitives::num::math::atan2f(-o.x, -o.y).to_degrees()
                };
                turned = 0.9 * turned + 6.0 * ((asked - was + 540.0).rem_euclid(360.0) - 180.0);
                view = FreeCamera::from_frame(&c.camera_render_frame().expect("a view")).yaw;
            }
            // The original's mouse turned the other way by its own settings.
            let off = (asked + view.to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
            (off.abs(), turned.abs())
        };
        frames(&mut c, 120, 0);
        let (behind, turned) = frames(&mut c, 60, pace);
        (behind, frames(&mut c, 20, 0).0, turned)
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn classic_comes_round_after_the_mouse_as_the_original_s_camera_does() {
        // Paces that turn the two alike: the same way behind for how fast they turn.
        for (steers, theirs, ours) in [(true, 20, 5), (false, 10, 5), (false, 40, 19)] {
            let original = view_behind_the_mouse(None, steers, true, theirs);
            let classic = view_behind_the_mouse(Some(MovementMode::Classic), steers, true, ours);
            assert!(
                (original.2 - classic.2).abs() < 0.15 * original.2,
                "turned alike: {original:?} {classic:?}"
            );
            assert!(
                (classic.0 - original.0).abs() < 4.0 && (classic.1 - original.1).abs() < 4.0,
                "steers {steers}: {classic:?}, the original's {original:?}"
            );
        }
        // The mouse turned the original's body no faster than this, however fast it went. Ours is
        // faced where the mouse has it, and leaves the view little further behind.
        let original = view_behind_the_mouse(None, true, true, 40);
        let classic = view_behind_the_mouse(Some(MovementMode::Classic), true, true, 20);
        assert!(classic.2 > 2.0 * original.2, "{original:?} {classic:?}");
        assert!(
            (classic.0 - original.0).abs() < 6.0 && (classic.1 - original.1).abs() < 4.0,
            "{classic:?}, the original's {original:?}"
        );
        for movement in [MovementMode::Character, MovementMode::Camera] {
            let quick = view_behind_the_mouse(Some(movement), true, true, 5);
            assert!(quick.0 < 5.0 && quick.1 < 0.1, "{movement:?}: {quick:?}");
        }
    }

    #[test]
    fn classic_s_view_trails_the_mouse_s_tilt_and_the_look_keys_but_not_at_the_eyes() {
        for (movement, eyes, trails) in [
            (MovementMode::Classic, false, true),
            (MovementMode::Classic, true, false),
            (MovementMode::Character, false, false),
        ] {
            let mut c = OrbitCamera::default();
            c.apply_settings(OrbitSettings::defaults(movement));
            c.set_first_person(eyes);
            let show = |c: &mut OrbitCamera, seconds: f32| {
                for _ in 0..60 {
                    c.ease(Vec3::ZERO, seconds / 60.0);
                }
                let s = c.shown.expect("shown");
                (wrap(c.yaw - s.yaw).abs(), (c.pitch - s.pitch).abs())
            };
            show(&mut c, 5.0);
            c.rotate(0.0, 60.0);
            c.turn_held(true, false, false, false, 0.05);
            let (turn, tilt) = (c.key_turn() * 0.05, 0.3);
            let rate = if trails { TRAIL_EASE } else { TURN_EASE };
            let left = pyreal_primitives::num::math::expf(-rate * 0.2);
            let (yaw, pitch) = show(&mut c, 0.2);
            assert!(
                (yaw - turn * left).abs() < 0.002 && (pitch - tilt * left).abs() < 0.002,
                "{movement:?}, eyes {eyes}: {yaw} {pitch}"
            );
        }
    }

    /// A body turning right on the spot for two seconds, then a third of a second after it stops,
    /// at 60 frames a second: how far the view is behind the way it faces at each, in degrees.
    /// `None` is the original game's own camera.
    fn view_behind_a_turn(movement: Option<MovementMode>, run: bool) -> (f32, f32) {
        let (mut c, mut t) = settled_body(OrbitSettings {
            movement: movement.unwrap_or_default(),
            ..OrbitSettings::default()
        });
        c.camera.orbit_active = movement.is_some();
        c.drawn_between_ticks = movement.is_some();
        c.camera.set_align_to_slope_preference(false);
        c.input.run = run;
        let mut frames = |c: &mut crate::character::Character, n: usize, turning: bool| {
            c.input.turn_right = turning;
            c.camera.orbit_turns_with_player = turning;
            for _ in 0..n {
                t += 1.0 / 60.0;
                c.update(pyreal_primitives::LocalTime(t));
                c.update_camera(
                    crate::camera::CameraInput::default(),
                    pyreal_primitives::LocalTime(t),
                    1.0 / 60.0,
                );
            }
            let view = FreeCamera::from_frame(&c.camera_render_frame().expect("a view")).yaw;
            let faces = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
            (faces + view.to_degrees() + 540.0).rem_euclid(360.0) - 180.0
        };
        frames(&mut c, 120, false);
        (frames(&mut c, 120, true), frames(&mut c, 20, false))
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn classic_comes_round_after_a_turn_as_the_original_s_camera_does() {
        for run in [false, true] {
            let original = view_behind_a_turn(None, run);
            let classic = view_behind_a_turn(Some(MovementMode::Classic), run);
            assert!(original.0 > 15.0, "{original:?}");
            assert!(
                (classic.0 - original.0).abs() < 3.0 && (classic.1 - original.1).abs() < 4.0,
                "run {run}: {classic:?}, the original's {original:?}"
            );
            let rigid = view_behind_a_turn(Some(MovementMode::Character), run);
            assert!(
                rigid.0.abs() < 0.1,
                "character-based rides with it: {rigid:?}"
            );
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn set_not_to_come_behind_it_keeps_its_side_of_a_turning_runner_until_reset_view() {
        let (mut c, mut t) = settled_body(as_the_original());
        c.camera.orbit.turn_on(70.0);
        c.input.forward = true;
        c.input.run = true;
        c.input.turn_right = true;
        c.camera.orbit_turns_with_player = true;
        frames_of(&mut c, &mut t, 200, crate::camera::CameraInput::default());
        c.input.turn_right = false;
        c.camera.orbit_turns_with_player = false;
        frames_of(&mut c, &mut t, 200, crate::camera::CameraInput::default());
        let kept = round_from_behind(&c);
        assert!((kept - 70.0).abs() < 1.0, "still at their side: {kept}");
        // Turned by the game, the same.
        c.camera.orbit.follow_behind = true;
        frames_of(&mut c, &mut t, 100, crate::camera::CameraInput::default());
        let kept = round_from_behind(&c);
        assert!(
            (kept - 70.0).abs() < 1.0,
            "and when the game turns them: {kept}"
        );
        c.camera.orbit.follow_behind = false;
        c.camera.orbit.reset_view();
        frames_of(&mut c, &mut t, 200, crate::camera::CameraInput::default());
        let back = round_from_behind(&c);
        assert!(back.abs() < 0.5, "Reset View goes behind them: {back}");
    }

    #[test]
    fn it_comes_behind_in_every_mode_but_classic_and_there_at_the_eyes() {
        let mut c = OrbitCamera::default();
        assert!(c.comes_behind());
        c.apply_settings(as_the_original());
        assert!(!c.comes_behind());
        c.turn_with_player(30.0);
        assert!(!c.settling_behind);
        c.set_first_person(true);
        assert!(c.comes_behind());
        c.set_first_person(false);
        c.apply_settings(OrbitSettings {
            movement: MovementMode::Character,
            ..as_the_original()
        });
        assert!(c.comes_behind());
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn trailing_it_falls_back_behind_a_runner_and_lets_a_jump_rise_on_the_screen() {
        for trailing in [true, false] {
            let settings = if trailing {
                as_the_original()
            } else {
                OrbitSettings {
                    movement: MovementMode::Character,
                    ..OrbitSettings::default()
                }
            };
            let (mut c, mut t) = settled_body(settings);
            c.set_run_rate(Some(2.0));
            c.input.forward = true;
            c.input.run = true;
            // On over the edge of the landblock, just past which the land loaded here ends.
            let began = c.position().cell.landblock();
            let mut last = looks(&c);
            let mut steps = Vec::new();
            let mut over = 0;
            while over < 6 {
                assert!(steps.len() < 144 * 20, "it comes to the edge");
                if c.position().cell.landblock() != began {
                    over += 1;
                }
                frames_of(&mut c, &mut t, 1, crate::camera::CameraInput::default());
                let now = looks(&c);
                let gap = |l: (Vec3, Vec3)| {
                    let (x, y, z) = (l.0.x - l.1.x, l.0.y - l.1.y, l.0.z - l.1.z);
                    (x * x + y * y + z * z).sqrt()
                };
                steps.push((gap(now) - gap(last)).abs());
                last = now;
            }
            let (own, shown) = last;
            let behind = ((own.x - shown.x).powi(2) + (own.y - shown.y).powi(2)).sqrt();
            // Eight metres a second.
            let want = if trailing { 8.0 / TRAIL_EASE } else { 0.0 };
            assert!((behind - want).abs() < 0.15, "{trailing}: {behind} {want}");
            let jump = steps.iter().copied().fold(0.0, f32::max);
            assert!(jump < 0.1, "{trailing}: it never jumps: {jump}");
            let (mut c, mut t) = settled_body(settings);
            c.set_jump_qualities(0.0, true, Some(300));
            assert_eq!(c.jump_with_extent(1.0), 0);
            let mut rise = 0.0_f32;
            for _ in 0..60 {
                frames_of(&mut c, &mut t, 1, crate::camera::CameraInput::default());
                let (own, shown) = looks(&c);
                rise = rise.max(own.z - shown.z);
            }
            if trailing {
                assert!(rise > 0.8, "the body rises before it: {rise}");
            } else {
                assert!(rise < 0.001, "the body stays put before it: {rise}");
            }
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn the_map_view_stands_far_above_and_goes_back_to_where_it_was() {
        let (mut c, mut t) = settled_body(as_the_original());
        // Out over a corner of the one landblock there is, 120 metres back being past its edges.
        c.camera.orbit.turn_on(45.0);
        frames_of(&mut c, &mut t, 60, crate::camera::CameraInput::default());
        let above = |c: &crate::character::Character| {
            c.camera_render_frame().expect("a view").origin.z - c.position().frame.origin.z
        };
        let before = above(&c);
        assert!(
            (before - 2.3).abs() < 0.3,
            "as high as the original's: {before}"
        );
        c.camera.orbit.toggle_map_view();
        frames_of(&mut c, &mut t, 1, crate::camera::CameraInput::default());
        let high = above(&c);
        assert!((high - 435.0).abs() < 2.0, "at once, and far above: {high}");
        c.camera.orbit.toggle_map_view();
        frames_of(&mut c, &mut t, 1, crate::camera::CameraInput::default());
        let back = above(&c);
        assert!((back - before).abs() < 0.05, "and at once back: {back}");
    }

    #[test]
    fn a_zoom_reset_view_and_first_person_leave_the_map_view_and_its_key_gives_back_the_eyes() {
        let set = OrbitCamera {
            distance: 4.0,
            pitch: -0.5,
            ..OrbitCamera::default()
        };
        let up = || {
            let mut c = set;
            c.toggle_map_view();
            assert!((c.set_distance() - MAP_DISTANCE).abs() < 1e-3);
            assert!((c.set_pitch() - MAP_PITCH).abs() < 1e-6);
            // Its tilt is its own there; turning it goes on.
            c.rotate(10.0, 50.0);
            c.turn_held(false, false, true, false, 0.5);
            c
        };
        let mut c = up();
        c.zoom(-1.0);
        assert!(!c.map_view);
        assert!((c.distance - 4.0).abs() < 1e-6 && (c.pitch + 0.5).abs() < 1e-6);
        let mut c = up();
        c.reset_view();
        assert!(!c.map_view && (c.distance - DEFAULT_DISTANCE).abs() < 1e-6);
        let mut c = up();
        c.set_first_person(true);
        assert!(!c.map_view && c.first_person);
        c.toggle_map_view();
        assert!(c.map_view && !c.first_person);
        c.toggle_map_view();
        assert!(!c.map_view && c.first_person, "back at the eyes");
    }

    /// The eye and the way it looks from a body facing north, as the original's own camera stands
    /// once it has come to rest in its floor view, and as this one does.
    #[test]
    fn the_floor_view_stands_and_looks_as_the_original_s() {
        use crate::camera::{
            CameraManager, CameraState, CameraTick, PivotState, GAMEPLAY_CAMERA_SCALE,
        };
        use pyreal_primitives::frame::V3 as _;
        let tick = CameraTick {
            now: 1.0,
            fps: 60.0,
            mouse_turning: false,
            player_heading: None,
        };
        let mut cm = CameraManager::new();
        let mut set = CameraState::new(&mut cm, pyreal_primitives::ObjectId(1), tick);
        set.set_scale(&mut cm, GAMEPLAY_CAMERA_SCALE);
        set.look_down(&mut cm, true);
        let body = PivotState {
            position: pyreal_primitives::Position::new(
                pyreal_primitives::CellId(0xA9B4_0001),
                Frame::new(Vec3::new(50.0, 60.0, 10.0), Quat::IDENTITY),
            ),
            part_position: None,
            velocity: Vec3::ZERO,
            in_contact: true,
            contact_normal: Vec3::new(0.0, 0.0, 1.0),
        };
        let mut original = body.position;
        for i in 1..600 {
            original = cm.update_camera(original, &body, None, f64::from(i) / 30.0);
        }
        let mut c = OrbitCamera::default();
        c.apply_settings(OrbitSettings::defaults(MovementMode::Classic));
        // Turned aside and tilted first: the floor view is squarely behind whatever it was.
        c.turn_held(true, false, true, false, 0.2);
        let at = OrbitCamera::pivot(body.position.frame.origin);
        c.ease(at, 0.1);
        c.toggle_floor_view();
        for _ in 0..600 {
            c.ease(at, 1.0 / 60.0);
        }
        for ours in [c.eye(at), c.shown_eye(at)] {
            let off = ours.origin.sub(original.frame.origin).mag2().sqrt();
            assert!(off < 0.02, "{ours:?} {original:?}");
            let (a, b) = (ours.rotation, original.frame.rotation);
            let same = (a.w * b.w + a.x * b.x + a.y * b.y + a.z * b.z).abs();
            assert!(same > 0.9999, "{ours:?} {original:?}");
        }
    }

    #[test]
    fn the_floor_view_s_keys_do_what_the_original_s_did() {
        let set = OrbitCamera {
            distance: 4.0,
            pitch: -0.5,
            settings: OrbitSettings::defaults(MovementMode::Classic),
            ..OrbitCamera::default()
        };
        let floor = || {
            let mut c = set;
            c.toggle_floor_view();
            assert!(c.floor_view && near(c.set_distance(), FLOOR_DISTANCE));
            c
        };
        let back = |c: &OrbitCamera| !c.floor_view && near(c.pitch, -0.5);
        // The original's 8, which looks down, takes it higher, and its 2 lower.
        let mut c = floor();
        c.turn_held(false, false, false, true, 0.1);
        assert!(near(c.set_distance(), FLOOR_DISTANCE + 0.1 * FLOOR_RATE));
        c.turn_held(false, false, false, true, 5.0);
        assert!(near(c.set_distance(), FLOOR_FAR));
        c.turn_held(false, false, true, false, 5.0);
        assert!(near(c.set_distance(), FLOOR_NEAR) && c.floor_view);
        assert!(near(c.pitch, -0.5), "its own tilt is kept");
        // Its key again, a turn and a zoom go back; the distance opened at is not zoomed.
        c.toggle_floor_view();
        assert!(back(&c) && near(c.distance, 4.0));
        let mut c = floor();
        c.turn_held(true, false, false, false, 0.1);
        assert!(back(&c) && c.yaw != set.yaw);
        let mut c = floor();
        c.zoom(-1.0);
        assert!(back(&c) && near(c.distance, 5.0));
        // Reset View and the eyes leave it, and the map view goes back past it.
        let mut c = floor();
        c.reset_view();
        assert!(!c.floor_view && near(c.distance, ORIGINAL_DISTANCE));
        let mut c = floor();
        c.set_first_person(true);
        assert!(!c.floor_view && c.first_person);
        c.toggle_floor_view();
        assert!(c.floor_view && !c.first_person);
        c.toggle_map_view();
        assert!(c.map_view && !c.floor_view);
        c.toggle_floor_view();
        assert!(
            !c.map_view && !c.floor_view && c.first_person,
            "back at the eyes"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_body_that_turns_in_the_floor_view_stays_facing_up_the_screen() {
        for settings in [
            as_the_original(),
            OrbitSettings::defaults(MovementMode::Character),
        ] {
            let still = crate::camera::CameraInput::default();
            let (mut c, mut t) = settled_body(settings);
            c.camera.orbit.turn_on(70.0);
            c.camera.orbit.toggle_floor_view();
            c.input.turn_right = true;
            frames_of(&mut c, &mut t, 100, still);
            c.input.turn_right = false;
            frames_of(&mut c, &mut t, 400, still);
            let eye = c.camera_render_frame().expect("a view").origin;
            let feet = c.position().frame.origin;
            let high = eye.z - feet.z;
            assert!((high - 3.6).abs() < 0.15, "{high}");
            let facing = pyreal_animation::frame::get_heading(&c.position().frame);
            let round = c.camera.orbit.facing_degrees() - facing;
            let round = (round + 540.0).rem_euclid(360.0) - 180.0;
            assert!(round.abs() < 0.5, "{round}");
        }
    }

    /// A body running at 144 frames a second, its physics ticking at its own 30 Hz: where it is
    /// drawn each frame, and how far it is drawn ahead of the point the orbit camera shows itself
    /// looking at.
    fn running_frames(between_ticks: bool) -> Vec<(f32, f32, f32)> {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = between_ticks;
        let fps = 144.0;
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character| {
            t += 1.0 / fps;
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let o = c.position().frame.origin;
            let off = c.drawn_offset();
            let drawn = Vec3::new(o.x + off.x, o.y + off.y, o.z + off.z);
            let shown = c.camera.orbit.shown_pivot(OrbitCamera::pivot(drawn));
            // The parts are placed where the body is drawn.
            let block = c.position().cell.landblock();
            let space = c.set_viewer_block((i32::from(block.x()), i32::from(block.y())));
            c.place_parts(space);
            let part = c.driver().part_array.parts[0].pos.origin;
            (drawn, shown, part)
        };
        for _ in 0..60 {
            frame(&mut c);
        }
        c.input.forward = true;
        c.input.run = true;
        // Up to speed first.
        for _ in 0..200 {
            frame(&mut c);
        }
        let flat = |a: Vec3, b: Vec3| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
        let (mut last, _, mut last_part) = frame(&mut c);
        (0..60)
            .map(|_| {
                let (drawn, shown, part) = frame(&mut c);
                let step = flat(drawn, last);
                let part_step = flat(part, last_part);
                last = drawn;
                last_part = part;
                (step, flat(drawn, shown), part_step)
            })
            .collect()
    }

    /// One frame of a run under the orbit camera, in the scene's fixed space: where the body is
    /// drawn, where the eye stands, the point it is shown looking at, and whether the body was
    /// drawn between ticks this frame.
    #[derive(Debug, Clone, Copy)]
    struct RunFrame {
        body: Vec3,
        eye: Vec3,
        look: Vec3,
        between: bool,
    }

    /// `frames` frames of a body running at `fps`, the camera turning `turn` degrees a second and
    /// the body turned each frame to face where the camera looks, as camera-based movement turns
    /// it.
    fn turning_run(fps: f64, turn: f32, frames: usize) -> Vec<RunFrame> {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = true;
        let block = c.position().cell.landblock();
        let block = (i32::from(block.x()), i32::from(block.y()));
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character, turning: bool| {
            t += 1.0 / fps;
            if turning {
                #[allow(clippy::cast_possible_truncation)]
                c.camera.orbit.turn_held(false, false, false, false, 0.0);
                #[allow(clippy::cast_possible_truncation)]
                let r = -(turn.to_radians()) * (1.0 / fps) as f32;
                c.camera.orbit.yaw = wrap(c.camera.orbit.yaw + r);
            }
            if c.camera.orbit.placed {
                c.face_heading(c.camera.orbit.movement_heading(false));
            }
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let space = c.set_viewer_block(block);
            c.place_parts(space);
            let off = c.drawn_offset();
            let o = c.render_frame().origin;
            let body = Vec3::new(o.x + off.x, o.y + off.y, o.z + off.z);
            let eye = c.render_frame_of(c.camera.viewer).origin;
            let pivot = OrbitCamera::pivot(body);
            let shown = c.camera.orbit.shown_pivot(pivot);
            RunFrame {
                body,
                eye,
                look: shown,
                between: off != Vec3::ZERO,
            }
        };
        for _ in 0..60 {
            frame(&mut c, false);
        }
        c.input.forward = true;
        c.input.run = true;
        for _ in 0..300 {
            frame(&mut c, false);
        }
        (0..frames).map(|_| frame(&mut c, true)).collect()
    }

    /// Walking forward from a dungeon room's back wall, the eye is let back out from where the
    /// wall held it over several frames, across the line into the room behind. Every frame the
    /// cell the world is drawn from is the cell the eye stands in: drawn from any other cell, the
    /// rooms in front of the eye are seen from behind their openings and none of them is drawn.
    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn walking_out_from_a_dungeon_wall_the_eye_is_drawn_from_the_cell_it_stands_in() {
        use pyreal_primitives::{CellId, Frame, Position, Quat};
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(&store, &region, 0x019E, (96.0, 96.0))
            .expect("a body");
        c.teleport(Position::new(
            CellId(0x019E_0114),
            Frame::new(
                Vec3::new(8.812_276, -42.201_912, 0.005),
                Quat::new(0.999_46, 0.0, 0.0, -0.032_867),
            ),
        ));
        c.camera.orbit_active = true;
        // Far enough back, and high enough, to reach the room behind.
        c.camera.orbit.distance = 6.0;
        c.camera.orbit.pitch = -0.3;
        let fps = 144.0;
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character| {
            t += 1.0 / fps;
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
        };
        for _ in 0..60 {
            frame(&mut c);
        }
        c.input.forward = true;
        let mut cells = std::collections::BTreeSet::new();
        for n in 0..400 {
            frame(&mut c);
            let drawn_from = c.camera.viewer_cell.expect("a cell to draw from");
            let stands_in = c
                .world
                .adjust_position(&c.camera.viewer, Vec3::ZERO)
                .and_then(|(_, cell)| cell)
                .expect("the eye stands in a cell");
            assert_eq!(
                drawn_from, stands_in,
                "frame {n}: drawn from {drawn_from:?} with the eye at {:?} in {stands_in:?}",
                c.camera.viewer
            );
            cells.insert(drawn_from.0);
        }
        assert!(
            cells.len() > 1,
            "the eye crossed from one cell into another: {cells:X?}"
        );
    }

    fn sub(a: Vec3, b: Vec3) -> Vec3 {
        Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
    }

    /// The share of frames whose step is far from the mean step (under half, or over one and a
    /// half times), and the largest step against the mean.
    fn unevenness(points: &[Vec3]) -> (f32, f32) {
        let steps: Vec<f32> = points
            .windows(2)
            .map(|w| sub(w[1], w[0]).magnitude())
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = steps.iter().sum::<f32>() / steps.len() as f32;
        #[allow(clippy::cast_precision_loss)]
        let odd = steps
            .iter()
            .filter(|s| **s < mean * 0.5 || **s > mean * 1.5)
            .count() as f32
            / steps.len() as f32;
        (odd, steps.iter().copied().fold(0.0, f32::max) / mean)
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_body_running_straight_or_as_the_camera_turns_is_drawn_and_followed_evenly_every_frame() {
        for (fps, turn) in [(200.0, 60.0), (144.0, 60.0), (200.0, 0.0)] {
            let f = turning_run(fps, turn, 200);
            assert!(
                f.iter().all(|r| r.between),
                "turned each frame, it is still drawn on its way between ticks ({fps} fps)"
            );
            let body: Vec<Vec3> = f.iter().map(|r| r.body).collect();
            let eye: Vec<Vec3> = f.iter().map(|r| r.eye).collect();
            assert!(
                f.iter()
                    .all(|r| sub(OrbitCamera::pivot(r.body), r.look).magnitude() < 1e-4),
                "it looks at the body where it is drawn"
            );
            let (odd, largest) = unevenness(&body);
            assert!(
                odd == 0.0 && largest < 1.6,
                "the body's steps even ({fps} fps): {odd} {largest}"
            );
            let (odd, largest) = unevenness(&eye);
            assert!(
                odd < 0.05 && largest < 1.6,
                "the eye's steps even ({fps} fps): {odd} {largest}"
            );
        }
    }

    /// A body running and turned by the game's own turning key under character-based movement,
    /// at 144 frames a second: each frame, how far the camera has come round, the way the body is
    /// drawn facing against the way the camera looks, and where the eye stands.
    fn turned_by_the_game(frames: usize) -> Vec<(f32, f32, Vec3)> {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = true;
        let block = c.position().cell.landblock();
        let block = (i32::from(block.x()), i32::from(block.y()));
        let fps = 144.0;
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character| {
            t += 1.0 / fps;
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let space = c.set_viewer_block(block);
            c.place_parts(space);
            let drawn = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
            let facing = c.camera.orbit.facing_degrees();
            let against = (drawn - facing + 540.0).rem_euclid(360.0) - 180.0;
            (facing, against, c.render_frame_of(c.camera.viewer).origin)
        };
        for _ in 0..60 {
            frame(&mut c);
        }
        c.input.forward = true;
        c.input.run = true;
        for _ in 0..200 {
            frame(&mut c);
        }
        c.input.turn_left = true;
        c.camera.orbit_turns_with_player = true;
        for _ in 0..100 {
            frame(&mut c);
        }
        (0..frames).map(|_| frame(&mut c)).collect()
    }

    /// One frame of the player's own turns under character-based movement: which turn it is in,
    /// seconds since that turn's key was let go (negative while it is held), the way the camera
    /// as shown looks, and how far, in degrees clockwise, the body is drawn facing from that way.
    #[derive(Debug, Clone, Copy)]
    struct KeyTurnFrame {
        turn: usize,
        since_let_go: f64,
        facing: f32,
        off: f32,
    }

    /// A body standing (or running, `running`) at `fps` under character-based movement, turned by
    /// each of `turns` in order (the left or the right turning key, held so many seconds, then a
    /// second with neither held), the keys read as the runtime reads them each frame before the
    /// body and then the camera are stepped.
    fn turned_by_the_keys(
        fps: f64,
        running: bool,
        turns: &[(pyreal_client_contract::actions::ActionId, f64)],
    ) -> Vec<KeyTurnFrame> {
        use pyreal_client_contract::actions::{Action, ActionId};
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        c.camera.orbit_active = true;
        c.camera.orbit.apply_settings(s);
        c.drawn_between_ticks = true;
        let block = c.position().cell.landblock();
        let block = (i32::from(block.x()), i32::from(block.y()));
        let mut keys = MovementKeys::default();
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character, keys: &MovementKeys| {
            t += 1.0 / fps;
            if c.camera.orbit.placed {
                c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
                let face = keys.facing(s, c.camera.orbit.movement_heading(false));
                c.camera.orbit.follow_behind =
                    keys.camera_follows_game_turn(face, c.is_moving_to());
            }
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let space = c.set_viewer_block(block);
            c.place_parts(space);
            let drawn = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
            let facing = c.camera.orbit.facing_degrees();
            (facing, (drawn - facing + 540.0).rem_euclid(360.0) - 180.0)
        };
        let press = |c: &mut crate::character::Character,
                     keys: &mut MovementKeys,
                     key: ActionId,
                     on: bool| {
            let e = if on {
                Action::begin(key)
            } else {
                Action::end(key)
            };
            for e in keys.convert(e, s) {
                match e.id {
                    a::TURN_LEFT => c.input.turn_left = e.is_start(),
                    a::TURN_RIGHT => c.input.turn_right = e.is_start(),
                    _ => {}
                }
            }
        };
        for _ in 0..60 {
            frame(&mut c, &keys);
        }
        if running {
            c.input.forward = true;
            c.input.run = true;
            for _ in 0..200 {
                frame(&mut c, &keys);
            }
        }
        let mut out = Vec::new();
        for (turn, &(key, held)) in turns.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (holding, after) = ((held * fps).round() as usize, fps.round() as usize);
            press(&mut c, &mut keys, key, true);
            #[allow(clippy::cast_precision_loss)]
            for n in 0..holding {
                let (facing, off) = frame(&mut c, &keys);
                out.push(KeyTurnFrame {
                    turn,
                    since_let_go: (n as f64 - holding as f64) / fps,
                    facing,
                    off,
                });
            }
            press(&mut c, &mut keys, key, false);
            #[allow(clippy::cast_precision_loss)]
            for n in 0..after {
                let (facing, off) = frame(&mut c, &keys);
                out.push(KeyTurnFrame {
                    turn,
                    since_let_go: n as f64 / fps,
                    facing,
                    off,
                });
            }
        }
        out
    }

    /// A body standing at `fps` under character-based movement, its camera turned `off` degrees
    /// clockwise by the mouse and left there a second, then the left turning key held for two
    /// seconds, read as the runtime reads it each frame before the body and then the camera are
    /// stepped: each frame from the press, how far, in degrees clockwise, the body is drawn facing
    /// from the way the camera as shown looks.
    fn turned_with_the_camera_off(fps: f64, off: f32) -> Vec<f32> {
        use pyreal_client_contract::actions::Action;
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        c.camera.orbit_active = true;
        c.camera.orbit.apply_settings(s);
        c.drawn_between_ticks = true;
        let mut keys = MovementKeys::default();
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character, keys: &MovementKeys| {
            t += 1.0 / fps;
            if c.camera.orbit.placed {
                c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
            }
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let drawn = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
            (drawn - c.camera.orbit.facing_degrees() + 540.0).rem_euclid(360.0) - 180.0
        };
        for _ in 0..60 {
            frame(&mut c, &keys);
        }
        c.camera.orbit.rotate(off.to_radians() / s.mouse_turn, 0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let second = fps.round() as usize;
        for _ in 0..second {
            frame(&mut c, &keys);
        }
        for e in keys.convert(Action::begin(a::TURN_LEFT), s) {
            c.input.turn_left = e.is_start();
        }
        (0..second * 2).map(|_| frame(&mut c, &keys)).collect()
    }

    /// What the camera kept and how it stood when the player was put down somewhere new.
    #[derive(Debug)]
    struct PutDown {
        /// The way the body was put facing, in degrees clockwise from north.
        heading: f32,
        /// Its tilt and distance before and after.
        kept: [(f32, f32); 2],
        /// For each frame after: the way the camera is shown looking, and the way the body is
        /// drawn facing, in degrees clockwise from north.
        frames: Vec<(f32, f32)>,
    }

    /// A body standing at 240 frames a second under `movement`, its camera turned off to one side,
    /// tilted and drawn back, put down 30 metres off facing `turn` degrees clockwise from the way
    /// it faced; under character-based movement the right turning key is held throughout, so the
    /// body is turning as it goes and as it arrives.
    fn put_down_somewhere_new(movement: MovementMode, turn: f32) -> PutDown {
        use pyreal_client_contract::actions::Action;
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let s = OrbitSettings::defaults(movement);
        c.camera.orbit_active = true;
        c.camera.orbit.apply_settings(s);
        c.drawn_between_ticks = true;
        let mut keys = MovementKeys::default();
        let fps = 240.0;
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character, keys: &MovementKeys| {
            t += 1.0 / fps;
            if c.camera.orbit.placed {
                c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
                if let Some(face) = keys.facing(s, c.camera.orbit.movement_heading(false)) {
                    c.face_heading(face);
                }
            }
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let drawn = pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn();
            (c.camera.orbit.facing_degrees(), drawn.rem_euclid(360.0))
        };
        for _ in 0..60 {
            frame(&mut c, &keys);
        }
        c.camera.orbit.rotate(80.0, 40.0);
        c.camera.orbit.zoom(-3.0);
        if movement.by_character() {
            for e in keys.convert(Action::begin(a::TURN_RIGHT), s) {
                c.input.turn_right = e.is_start();
            }
        }
        for _ in 0..120 {
            frame(&mut c, &keys);
        }
        let before = (c.camera.orbit.pitch, c.camera.orbit.distance);
        let mut there = c.position();
        let heading = pyreal_animation::frame::get_heading(&there.frame) + turn;
        there.frame.origin.x += 24.0;
        there.frame.origin.y += 18.0;
        pyreal_primitives::frame::set_heading(&mut there.frame, heading);
        c.teleport(there);
        let frames = (0..60).map(|_| frame(&mut c, &keys)).collect();
        PutDown {
            heading: heading.rem_euclid(360.0),
            kept: [before, (c.camera.orbit.pitch, c.camera.orbit.distance)],
            frames,
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn put_down_somewhere_new_it_stands_directly_behind_the_new_facing_at_once_in_either_movement()
    {
        let off = |a: f32, b: f32| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs();
        for movement in MovementMode::ALL {
            for turn in [30.0, 135.0, -100.0] {
                let p = put_down_somewhere_new(movement, turn);
                // On the first frame the body is drawn facing the way it was put (turned a tick on
                // at most, the turning key held), and the camera stands directly behind it.
                let (facing, drawn) = p.frames[0];
                assert!(
                    off(facing, drawn) < 0.01 && off(drawn, p.heading) < 3.5,
                    "{movement:?}, turned {turn}: directly behind the new facing on the first \
                     frame: put facing {}, the camera looks {facing}, the body is drawn facing \
                     {drawn}",
                    p.heading
                );
                // From there it rides with the body (character-based, the key still held) or
                // stays put (camera-based): never brought across from the old facing.
                let worst = p
                    .frames
                    .iter()
                    .map(|(f, d)| off(*f, *d))
                    .fold(0.0, f32::max);
                // Classic comes round after the key's turn, as far behind as a walking turn leaves it.
                let most = if movement == MovementMode::Classic {
                    18.0
                } else {
                    0.05
                };
                assert!(
                    worst < most,
                    "{movement:?}, turned {turn}: behind the body as it is drawn after: {worst}"
                );
                let steps = p
                    .frames
                    .windows(2)
                    .map(|w| off(w[1].1, w[0].1))
                    .fold(0.0, f32::max);
                assert!(
                    steps < 4.0,
                    "{movement:?}, turned {turn}: the body is drawn facing the way it was put, \
                     not turning across from the way it faced: {steps} degrees in a frame"
                );
                let [(pitch0, distance0), (pitch1, distance1)] = p.kept;
                let start = OrbitSettings::defaults(movement).start();
                assert!(
                    (pitch0 - pitch1).abs() < 1e-6 && (distance0 - distance1).abs() < 1e-6,
                    "{movement:?}: its tilt and distance kept: {:?}",
                    p.kept
                );
                assert!(
                    (pitch0 - start.1).abs() > 0.1 && (distance0 - start.0).abs() > 1.0,
                    "the tilt and distance were the player's own: {:?}",
                    p.kept
                );
            }
        }
    }

    /// One frame after the movement keys are let go: how far ahead of where physics has the body
    /// it is drawn, along the way physics has it facing, in metres; how far round past the way
    /// physics has it facing it is drawn, in the way it was turning, in degrees; and how far
    /// physics has carried it since the keys were let go, in metres.
    #[derive(Debug, Clone, Copy)]
    struct LetGoFrame {
        ahead: f32,
        turned_past: f32,
        carried: f32,
    }

    /// A body run forward at `fps` under the orbit camera (turning left as it goes, `turning`),
    /// drawn between ticks, until it is up to speed, then the keys let go and a second run on.
    fn let_go_of_the_run(fps: f64, turning: bool) -> Vec<LetGoFrame> {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = true;
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character| {
            t += 1.0 / fps;
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
        };
        for _ in 0..60 {
            frame(&mut c);
        }
        c.input.forward = true;
        c.input.run = true;
        c.input.turn_left = turning;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let second = fps.round() as usize;
        for _ in 0..second {
            frame(&mut c);
        }
        c.input.forward = false;
        c.input.turn_left = false;
        let start = c.position().frame.origin;
        (0..second)
            .map(|_| {
                frame(&mut c);
                let at = c.position().frame;
                let h = pyreal_animation::frame::get_heading(&at).to_radians();
                let facing = Vec3::new(
                    pyreal_primitives::num::math::sinf(h),
                    pyreal_primitives::num::math::cosf(h),
                    0.0,
                );
                let off = c.drawn_offset();
                // Turning left, the drawn body is round past physics when it is turned further
                // left (anticlockwise) than physics has it.
                LetGoFrame {
                    ahead: off.x * facing.x + off.y * facing.y,
                    turned_past: if turning { -c.drawn_turn() } else { 0.0 },
                    carried: sub(at.origin, start).magnitude(),
                }
            })
            .collect()
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn let_go_of_a_run_the_body_is_never_drawn_further_on_than_physics_has_it() {
        for fps in [240.0, 60.0] {
            for turning in [false, true] {
                let f = let_go_of_the_run(fps, turning);
                let carried = f.last().expect("frames").carried;
                assert!(
                    carried > 0.3,
                    "{fps} fps: the body went on a little: {carried} m"
                );
                let ahead = f.iter().map(|r| r.ahead).fold(f32::MIN, f32::max);
                assert!(
                    ahead <= 1e-4,
                    "{fps} fps, turning {turning}: never drawn ahead of physics: {ahead} m"
                );
                let past = f.iter().map(|r| r.turned_past).fold(f32::MIN, f32::max);
                assert!(
                    past <= 1e-3,
                    "{fps} fps, turning {turning}: never drawn turned past physics: {past} degrees"
                );
                // Within half a second of physics stopping it, the body is drawn where it stopped.
                let last = f.last().expect("frames");
                assert!(
                    last.ahead.abs() < 1e-3 && last.turned_past.abs() < 1e-2,
                    "{fps} fps, turning {turning}: at rest where physics stopped it: {last:?}"
                );
            }
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn turned_by_the_turning_keys_it_rides_behind_the_body_and_stops_directly_behind_it() {
        for (fps, running) in [(240.0, false), (240.0, true), (60.0, false), (60.0, true)] {
            // A turn left, one back right, and another right, each from where the last left it.
            let f = turned_by_the_keys(
                fps,
                running,
                &[
                    (a::TURN_LEFT, 0.75),
                    (a::TURN_RIGHT, 0.75),
                    (a::TURN_RIGHT, 0.5),
                ],
            );
            let first = f.first().expect("frames").facing;
            let let_go = f
                .iter()
                .find(|r| r.since_let_go >= 0.0)
                .expect("the key let go")
                .facing;
            let turned = ((first - let_go + 540.0).rem_euclid(360.0) - 180.0).abs();
            assert!(
                turned > 30.0,
                "{fps} fps: the body turned: {turned} degrees"
            );
            for turn in 0..3 {
                let worst = |held: bool| {
                    f.iter()
                        .filter(|r| r.turn == turn && (r.since_let_go < 0.0) == held)
                        .map(|r| r.off.abs())
                        .fold(0.0, f32::max)
                };
                let (held, after) = (worst(true), worst(false));
                assert!(
                    held < 0.05,
                    "{fps} fps, running {running}, turn {turn}: it rides behind the body as it \
                     turns rather than swinging round to catch it up: {held} degrees off"
                );
                assert!(
                    after < 0.05,
                    "{fps} fps, running {running}, turn {turn}: it stops as the body stops, \
                     neither short of it nor swinging past: {after} degrees off"
                );
                let last = f.iter().rfind(|r| r.turn == turn).expect("frames").off;
                assert!(
                    last.abs() < 0.01,
                    "{fps} fps, running {running}, turn {turn}: directly behind: {last} degrees"
                );
            }
        }
    }

    /// The camera stops with the body whichever frame between two physics steps the turning key
    /// is let go on, including one just before a step that leaves the stopped body facing a few
    /// millionths of a degree from where it stood.
    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn whichever_frame_the_turning_key_is_let_go_on_the_camera_stops_directly_behind() {
        for fps in [60.0, 144.0] {
            let mut off = Vec::new();
            for k in 0..24 {
                let held = 0.75 + f64::from(k) / fps;
                let f =
                    turned_by_the_keys(fps, false, &[(a::TURN_LEFT, 0.75), (a::TURN_RIGHT, held)]);
                let worst = f
                    .iter()
                    .filter(|r| r.turn == 1 && r.since_let_go >= 0.0)
                    .map(|r| r.off.abs())
                    .fold(0.0, f32::max);
                if worst >= 0.05 {
                    off.push((k, worst));
                }
            }
            assert!(
                off.is_empty(),
                "{fps} fps: let go so many frames after three quarters of a second, the camera was \
                 left so many degrees off the body: {off:?}"
            );
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn turned_off_to_one_side_a_turning_key_brings_it_round_behind_the_turning_body_quickly() {
        for fps in [60.0, 240.0] {
            let f = turned_with_the_camera_off(fps, 90.0);
            assert!(
                f[0] < -80.0,
                "{fps} fps: it starts a quarter round: {}",
                f[0]
            );
            let n = f.iter().rposition(|o| o.abs() >= 1.0).map_or(0, |i| i + 1);
            #[allow(clippy::cast_precision_loss)]
            let t = (n + 1) as f64 / fps;
            assert!(
                (0.15..=0.25).contains(&t),
                "{fps} fps: round within a degree of behind the turning body in {t} s"
            );
            let past = f.iter().copied().fold(f32::MIN, f32::max);
            assert!(
                past < 0.05,
                "{fps} fps: never swung past behind the body: {past} degrees"
            );
            let last = f.last().expect("frames").abs();
            assert!(last < 0.05, "{fps} fps: riding directly behind: {last}");
        }
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_body_the_turning_keys_turn_is_drawn_turning_and_followed_evenly_every_frame() {
        let f = turned_by_the_game(200);
        let turns: Vec<f32> = f
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0 + 540.0).rem_euclid(360.0) - 180.0).abs())
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = turns.iter().sum::<f32>() / turns.len() as f32;
        assert!(mean > 0.1, "it turns: {mean} degrees a frame");
        assert!(
            turns.iter().all(|s| *s > mean * 0.5 && *s < mean * 1.6),
            "the camera comes round a little every frame, not a tick's turn at once: {turns:?}"
        );
        let wobble = f
            .windows(2)
            .map(|w| (w[1].1 - w[0].1).abs())
            .fold(0.0, f32::max);
        assert!(
            wobble < 0.01,
            "the body keeps its way before the camera from frame to frame: {wobble}"
        );
        let eye: Vec<Vec3> = f.iter().map(|r| r.2).collect();
        let (odd, largest) = unevenness(&eye);
        assert!(
            odd < 0.05 && largest < 1.6,
            "the eye's steps even: {odd} {largest}"
        );
    }

    #[test]
    fn a_camera_held_short_comes_in_at_once_and_goes_back_out_gently() {
        assert!(
            (eased_shortfall(0.0, 0.4, 0.005) - 0.4).abs() < 1e-6,
            "in at once"
        );
        let out = eased_shortfall(0.4, 0.0, 0.005);
        assert!(out > 0.38 && out < 0.4, "out a little in a frame: {out}");
        let mut s = 0.4;
        for _ in 0..200 {
            s = eased_shortfall(s, 0.0, 0.005);
        }
        assert!(s < 0.01, "out in about a second: {s}");
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_running_body_under_the_orbit_camera_is_drawn_moving_every_frame_and_steady_before_it() {
        let frames = running_frames(true);
        let steps: Vec<f32> = frames.iter().map(|(s, _, _)| *s).collect();
        let mean = steps.iter().sum::<f32>() / steps.len() as f32;
        assert!(mean > 0.005, "it runs: {mean}");
        // Every frame it moves: never still and never more than one tick's catch-up at once (the
        // run's own steps come in whole animation frames, so now and then a tick carries two).
        assert!(
            steps.iter().all(|s| *s > mean * 0.5 && *s < mean * 2.5),
            "a step every frame: {steps:?}"
        );
        let wobble = frames
            .windows(2)
            .map(|w| (w[1].1 - w[0].1).abs())
            .fold(0.0, f32::max);
        assert!(
            wobble < 0.001,
            "it stands still before the camera from frame to frame: {wobble}"
        );
        // Its parts go with it, every frame.
        assert!(frames.iter().all(|(_, _, p)| *p > mean * 0.5), "{frames:?}");
        // Drawn where physics has it, as the game's own camera draws it, it stands still between
        // ticks and jumps on them.
        let ticked_only = running_frames(false);
        assert!(ticked_only.iter().filter(|(_, _, p)| *p == 0.0).count() > 30);
    }

    #[test]
    fn placed_behind_a_player_it_looks_the_way_they_face_and_stands_behind_and_above() {
        let mut c = OrbitCamera::default();
        // Facing east.
        c.place_behind(90.0);
        let eye = c.eye(Vec3::new(0.0, 0.0, 1.5));
        assert!(eye.origin.x < -1.0, "behind, to the west: {:?}", eye.origin);
        assert!(eye.origin.z > 1.5, "above the pivot");
        assert!(near(c.movement_heading(false), 90.0));
        assert!(near(c.movement_heading(true), 270.0));
    }

    #[test]
    fn it_faces_the_way_the_player_moves_and_round_at_them_in_the_front_view() {
        let mut c = OrbitCamera::default();
        c.place_behind(90.0);
        assert!(
            near(c.facing_degrees(), 90.0),
            "set behind, it faces as the player does"
        );
        c.ease(Vec3::ZERO, 1.0 / 60.0);
        assert!(near(c.facing_degrees(), 90.0), "and as shown");
        c.front_view = true;
        for _ in 0..240 {
            c.ease(Vec3::ZERO, 1.0 / 60.0);
        }
        assert!(
            near(c.facing_degrees(), 270.0),
            "turned round to the player's front"
        );
    }

    #[test]
    fn its_turn_speeds_tilt_limits_and_height_come_from_its_settings() {
        // Twice the pointer speed turns twice as far for the same movement.
        let turned = |mouse_turn: f32| {
            let mut c = OrbitCamera::default();
            c.apply_settings(OrbitSettings {
                mouse_turn,
                ..OrbitSettings::default()
            });
            c.place_behind(0.0);
            c.rotate(100.0, 0.0);
            c.movement_heading(false)
        };
        assert!((turned(0.004) * 2.0 - turned(0.008)).abs() < 0.01);
        // The look keys at their own speed.
        let mut c = OrbitCamera::default();
        c.apply_settings(OrbitSettings {
            key_turn: 3.0,
            ..OrbitSettings::default()
        });
        c.place_behind(0.0);
        c.turn_held(false, true, false, false, 0.1);
        assert!(near(c.movement_heading(false), 0.3_f32.to_degrees()));
        // Tilted as far as the limits allow, and brought inside new ones at once.
        let mut c = OrbitCamera::default();
        c.apply_settings(OrbitSettings {
            pitch_min: -0.5,
            pitch_max: 0.2,
            ..OrbitSettings::default()
        });
        c.rotate(0.0, -10_000.0);
        assert!((c.pitch - 0.2).abs() < 1e-6, "no higher than the top limit");
        c.rotate(0.0, 10_000.0);
        assert!(
            (c.pitch + 0.5).abs() < 1e-6,
            "no lower than the bottom limit"
        );
        c.apply_settings(OrbitSettings {
            pitch_min: -0.2,
            ..OrbitSettings::default()
        });
        assert!((c.pitch + 0.2).abs() < 1e-6, "new limits bring it in");
        // The point it looks at, raised by the height.
        let feet = Vec3::new(10.0, 20.0, 30.0);
        let mut c = OrbitCamera::default();
        assert_eq!(c.raised_pivot(feet), OrbitCamera::pivot(feet));
        c.apply_settings(OrbitSettings {
            height: 0.75,
            ..OrbitSettings::default()
        });
        assert!((c.raised_pivot(feet).z - (30.0 + PIVOT_HEIGHT + 0.75)).abs() < 1e-5);
    }

    #[test]
    fn the_pointer_turns_it_and_each_axis_can_be_reversed() {
        let mut c = OrbitCamera::default();
        c.place_behind(0.0);
        c.rotate(100.0, 0.0);
        // Moving right looks right: the heading grows clockwise.
        assert!(c.movement_heading(false) > 0.0 && c.movement_heading(false) < 90.0);
        let pitch = c.pitch;
        c.rotate(0.0, -50.0);
        assert!(c.pitch > pitch, "moving up looks up");
        let mut r = OrbitCamera {
            settings: OrbitSettings {
                reverse_x: true,
                reverse_y: true,
                ..OrbitSettings::default()
            },
            ..OrbitCamera::default()
        };
        r.place_behind(0.0);
        r.rotate(100.0, -50.0);
        assert!(
            r.movement_heading(false) > 270.0,
            "reversed: moving right looks left"
        );
        assert!(r.pitch < DEFAULT_PITCH, "reversed: moving up looks down");
    }

    #[test]
    fn the_wheel_brings_it_closer_within_its_limits() {
        let mut c = OrbitCamera {
            distance: 6.0,
            ..OrbitCamera::default()
        };
        c.zoom(2.0);
        assert!(near(c.distance, 4.0));
        c.zoom(100.0);
        assert!(near(c.distance, MIN_DISTANCE));
        assert!(near(MIN_DISTANCE, 1.0));
        c.zoom(-100.0);
        assert!(near(c.distance, MAX_DISTANCE));
        assert!(near(MAX_DISTANCE, 15.0));
    }

    #[test]
    fn a_zoom_begun_steps_a_notch_at_once_and_goes_on_only_while_held() {
        let mut c = OrbitCamera::default();
        c.start_zoom(true);
        assert!(
            near(c.distance, DEFAULT_DISTANCE - ZOOM_STEP),
            "a notch at once"
        );
        c.step_zoom(0.1);
        assert!(
            near(c.distance, DEFAULT_DISTANCE - ZOOM_STEP),
            "not yet held"
        );
        c.step_zoom(0.5);
        assert!(
            c.distance < DEFAULT_DISTANCE - ZOOM_STEP,
            "held, it goes on"
        );
        let at = c.distance;
        c.stop_zoom();
        c.step_zoom(1.0);
        assert!(near(c.distance, at), "let go, it stops");
        c.start_zoom(false);
        assert!(near(c.distance, at + ZOOM_STEP));
    }

    #[test]
    fn the_front_view_turns_the_camera_round_but_not_the_way_the_player_moves() {
        let mut c = OrbitCamera::default();
        c.place_behind(0.0);
        let behind = c.eye(Vec3::ZERO);
        c.front_view = true;
        let front = c.eye(Vec3::ZERO);
        assert!(behind.origin.y < 0.0 && front.origin.y > 0.0);
        assert!(near(c.movement_heading(false), 0.0));
    }

    use pyreal_client_contract::actions::{Action, ActionId};

    fn camera(sidestep: bool) -> OrbitSettings {
        OrbitSettings {
            sidestep,
            ..OrbitSettings::default()
        }
    }

    fn ids(out: &[Action]) -> Vec<(ActionId, bool)> {
        out.iter().map(|e| (e.id, e.is_start())).collect()
    }

    #[test]
    fn running_the_way_the_keys_point_any_key_runs_forward_until_the_last_is_let_go() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
            [(a::MOVE_FORWARD, true)]
        );
        assert!(
            k.convert(Action::begin(a::MOVE_BACKWARD), s).is_empty(),
            "already running"
        );
        assert!(
            k.convert(Action::end(a::TURN_LEFT), s).is_empty(),
            "Back still held"
        );
        assert_eq!(
            ids(&k.convert(Action::end(a::MOVE_BACKWARD), s)),
            [(a::MOVE_FORWARD, false)]
        );
    }

    #[test]
    fn running_the_way_the_keys_point_the_player_faces_their_direction_against_the_camera() {
        let h = |forward, back, left, right| HeldMovement {
            forward,
            back,
            left,
            right,
            mouse: false,
            stick: None,
        };
        // A camera looking east.
        assert!(near(
            h(true, false, false, false).heading(90.0, false).unwrap(),
            90.0
        ));
        assert!(near(
            h(false, true, false, false).heading(90.0, false).unwrap(),
            270.0
        ));
        assert!(near(
            h(false, false, true, false).heading(90.0, false).unwrap(),
            0.0
        ));
        assert!(near(
            h(false, false, false, true).heading(90.0, false).unwrap(),
            180.0
        ));
        assert!(near(
            h(true, false, true, false).heading(90.0, false).unwrap(),
            45.0
        ));
        assert!(near(
            h(false, true, false, true).heading(90.0, false).unwrap(),
            225.0
        ));
        assert_eq!(h(false, false, false, false).heading(90.0, false), None);
        // Stepping sideways: the camera's way, or away from it on Back alone.
        assert!(near(
            h(false, false, true, false).heading(90.0, true).unwrap(),
            90.0
        ));
        assert!(near(
            h(false, true, true, false).heading(90.0, true).unwrap(),
            270.0
        ));
    }

    #[test]
    fn stepping_sideways_facing_the_camera_left_and_right_stay_across_its_view() {
        let mut k = MovementKeys::default();
        let s = camera(true);
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
            [(a::STRAFE_LEFT, true)]
        );
        // Back: running forward, facing the camera, so the camera's left is the player's right.
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_BACKWARD), s)),
            [
                (a::MOVE_FORWARD, true),
                (a::STRAFE_LEFT, false),
                (a::STRAFE_RIGHT, true)
            ]
        );
        assert_eq!(
            ids(&k.convert(Action::end(a::TURN_LEFT), s)),
            [(a::STRAFE_RIGHT, false)]
        );
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_RIGHT), s)),
            [(a::STRAFE_LEFT, true)],
            "the camera's right, facing it"
        );
    }

    #[test]
    fn under_character_based_movement_the_keys_are_the_games_own_but_still_noted() {
        let mut k = MovementKeys::default();
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_BACKWARD), s)),
            [(a::MOVE_BACKWARD, true)]
        );
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
            [(a::TURN_LEFT, true)]
        );
        assert!(k.held.left && k.held.back);
    }

    #[test]
    fn under_character_based_movement_the_turning_keys_step_sideways_while_the_mouse_steers() {
        let mut k = MovementKeys::default();
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        // The right button held: the mouse steers, and a turning key steps that way instead.
        k.buttons.1 = true;
        assert!(k.steering_changed(s).is_empty(), "nothing held to change");
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
            [(a::STRAFE_LEFT, true)]
        );
        assert_eq!(
            ids(&k.convert(Action::repeat(a::TURN_LEFT, 1), s)),
            [(a::STRAFE_LEFT, true)]
        );
        // Let go, the key goes on as a turn; pressed again, a step again.
        k.buttons.1 = false;
        assert_eq!(
            ids(&k.steering_changed(s)),
            [(a::STRAFE_LEFT, false), (a::TURN_LEFT, true)]
        );
        k.buttons.1 = true;
        assert_eq!(
            ids(&k.steering_changed(s)),
            [(a::TURN_LEFT, false), (a::STRAFE_LEFT, true)]
        );
        assert_eq!(
            ids(&k.convert(Action::end(a::TURN_LEFT), s)),
            [(a::STRAFE_LEFT, false)]
        );
        // Both buttons running steer too.
        k.buttons = (false, false);
        k.held.mouse = true;
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_RIGHT), s)),
            [(a::STRAFE_RIGHT, true)]
        );
        // Camera-based movement has its own sideways keys: a button changes nothing held.
        k.held.mouse = false;
        assert!(k.steering_changed(camera(false)).is_empty());
    }

    #[test]
    fn while_a_spell_is_cast_the_keys_back_up_and_step_under_camera_based_movement() {
        let character = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        for s in [camera(false), camera(true)] {
            let mut k = MovementKeys::default();
            assert!(k.set_casting(true, s).is_empty(), "{s:?}: nothing held");
            assert!(k.locked());
            // S and A held through the cast: backing up and stepping left, nothing turned.
            assert_eq!(
                ids(&k.convert(Action::begin(a::MOVE_BACKWARD), s)),
                [(a::MOVE_BACKWARD, true)],
                "{s:?}"
            );
            assert_eq!(
                ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
                [(a::STRAFE_LEFT, true)],
                "{s:?}"
            );
            assert_eq!(k.facing(s, 90.0), None, "{s:?}: the facing is held");
            assert!(!k.camera_turns_with_player(s), "{s:?}");
            assert!(
                k.camera_follows_game_turn(k.facing(s, 90.0), true),
                "{s:?}: the camera comes behind as the game turns the player to the target"
            );
            // The cast ends with the keys still held: they go on as they were.
            assert!(k.set_casting(false, s).is_empty(), "{s:?}");
            assert!(k.locked(), "{s:?}: held until the keys are let go");
            assert_eq!(k.facing(s, 90.0), None, "{s:?}");
            assert_eq!(
                ids(&k.convert(Action::end(a::TURN_LEFT), s)),
                [(a::STRAFE_LEFT, false)],
                "{s:?}"
            );
            assert_eq!(
                ids(&k.convert(Action::end(a::MOVE_BACKWARD), s)),
                [(a::MOVE_BACKWARD, false)],
                "{s:?}"
            );
            assert!(!k.locked(), "{s:?}: let go");
        }
        // S alone backs up rather than turning round to run.
        let mut k = MovementKeys::default();
        let _ = k.set_casting(true, camera(false));
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_BACKWARD), camera(false))),
            [(a::MOVE_BACKWARD, true)]
        );
        assert_eq!(k.facing(camera(false), 90.0), None);
        // A cast begun running forward walks on ahead without a stop.
        let mut k = MovementKeys::default();
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_FORWARD), camera(false))),
            [(a::MOVE_FORWARD, true)]
        );
        assert!(k.set_casting(true, camera(false)).is_empty());
        assert_eq!(
            ids(&k.convert(Action::end(a::MOVE_FORWARD), camera(false))),
            [(a::MOVE_FORWARD, false)]
        );
        // Outside a cast, A runs (camera-based) or turns (character-based) as before.
        let mut k = MovementKeys::default();
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), camera(false))),
            [(a::MOVE_FORWARD, true)]
        );
        assert!(k.facing(camera(false), 90.0).is_some());
        assert!(MovementKeys::default().camera_follows_game_turn(None, true));
        let mut k = MovementKeys::default();
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), character)),
            [(a::TURN_LEFT, true)]
        );
        assert!(k.camera_turns_with_player(character));
    }

    #[test]
    fn under_character_based_movement_the_keys_are_the_games_own_through_a_cast() {
        for movement in [MovementMode::Classic, MovementMode::Character] {
            let s = OrbitSettings::defaults(movement);
            // Each key asks for its own action whether it is pressed before the cast, in it or
            // after it, and a cast beginning or ending changes nothing held.
            let keys = [
                a::MOVE_FORWARD,
                a::MOVE_BACKWARD,
                a::TURN_LEFT,
                a::TURN_RIGHT,
                a::STRAFE_LEFT,
                a::STRAFE_RIGHT,
            ];
            for id in keys {
                let mut k = MovementKeys::default();
                assert_eq!(ids(&k.convert(Action::begin(id), s)), [(id, true)]);
                assert!(k.set_casting(true, s).is_empty(), "{movement:?}: {id:?}");
                assert_eq!(ids(&k.convert(Action::end(id), s)), [(id, false)]);
                assert_eq!(ids(&k.convert(Action::begin(id), s)), [(id, true)]);
                let turns = id == a::TURN_LEFT || id == a::TURN_RIGHT;
                assert_eq!(
                    k.camera_turns_with_player(s),
                    turns,
                    "{movement:?}: {id:?}: the camera goes round with a turn alone"
                );
                assert!(k.set_casting(false, s).is_empty(), "{movement:?}: {id:?}");
                assert!(!k.locked(), "{movement:?}: over with the cast");
                assert_eq!(ids(&k.convert(Action::end(id), s)), [(id, false)]);
            }
            // The right button held, the mouse has the turning and the keys step, cast or not.
            let mut k = MovementKeys::default();
            let _ = k.set_casting(true, s);
            k.buttons.1 = true;
            assert_eq!(
                ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
                [(a::STRAFE_LEFT, true)],
                "{movement:?}"
            );
        }
    }

    /// A body backing up and stepping left at 144 frames a second while a spell is cast, under
    /// `s`, with the keys read as the runtime reads them: its heading and the camera's turn at the
    /// start and the end, and how far it went back and left against the way it faces.
    fn backing_left_while_casting(s: OrbitSettings) -> (f32, f32, f32, f32, f32, f32) {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        c.camera.orbit_active = true;
        c.drawn_between_ticks = true;
        let fps = 144.0;
        let mut t = 10.0;
        let mut keys = MovementKeys::default();
        let mut frame = |c: &mut crate::character::Character, keys: &MovementKeys| {
            t += 1.0 / fps;
            if c.camera.orbit.placed {
                let camera = c.camera.orbit.movement_heading(false);
                if let Some(face) = keys.facing(s, camera) {
                    c.face_heading(face);
                }
            }
            c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
        };
        for _ in 0..60 {
            frame(&mut c, &keys);
        }
        // The camera looks off to one side of the way the player faces.
        c.camera.orbit.yaw = wrap(c.camera.orbit.yaw + 1.0);
        for _ in 0..30 {
            frame(&mut c, &keys);
        }
        let start = c.position().frame.origin;
        let heading = pyreal_animation::frame::get_heading(&c.position().frame);
        let yaw = c.camera.orbit.yaw;
        let mut asked = Vec::new();
        asked.extend(keys.set_casting(true, s));
        asked.extend(keys.convert(Action::begin(a::MOVE_BACKWARD), s));
        asked.extend(keys.convert(Action::begin(a::TURN_LEFT), s));
        for e in &asked {
            let on = e.is_start();
            match e.id {
                a::MOVE_FORWARD => c.input.forward = on,
                a::MOVE_BACKWARD => c.input.back = on,
                a::STRAFE_LEFT => c.input.step_left = on,
                a::STRAFE_RIGHT => c.input.step_right = on,
                a::TURN_LEFT => c.input.turn_left = on,
                a::TURN_RIGHT => c.input.turn_right = on,
                _ => {}
            }
        }
        for _ in 0..200 {
            frame(&mut c, &keys);
        }
        let end = c.position().frame.origin;
        let h = heading.to_radians();
        let (ahead, right) = (
            Vec3::new(
                pyreal_primitives::num::math::sinf(h),
                pyreal_primitives::num::math::cosf(h),
                0.0,
            ),
            Vec3::new(
                pyreal_primitives::num::math::cosf(h),
                -pyreal_primitives::num::math::sinf(h),
                0.0,
            ),
        );
        let moved = sub(end, start);
        (
            heading,
            pyreal_animation::frame::get_heading(&c.position().frame),
            yaw,
            c.camera.orbit.yaw,
            -moved.dot(ahead),
            -moved.dot(right),
        )
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn backing_up_and_stepping_left_while_a_spell_is_cast_keeps_the_facing_and_the_camera() {
        let (h0, h1, y0, y1, back, left) = backing_left_while_casting(camera(false));
        assert!(
            ((h1 - h0 + 540.0).rem_euclid(360.0) - 180.0).abs() < 0.01,
            "the facing is held: {h0} to {h1}"
        );
        assert!(
            wrap(y1 - y0).abs() < 1e-4,
            "the camera is held: {y0} to {y1}"
        );
        assert!(
            back > 0.5 && left > 0.5,
            "it went back and left: {back} back, {left} left"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn under_character_based_movement_a_turning_key_turns_the_body_and_camera_through_a_cast() {
        for movement in [MovementMode::Classic, MovementMode::Character] {
            let (h0, h1, y0, y1, ..) =
                backing_left_while_casting(OrbitSettings::defaults(movement));
            let turned = (h1 - h0 + 540.0).rem_euclid(360.0) - 180.0;
            assert!(turned.abs() > 20.0, "{movement:?}: turned {turned} degrees");
            assert!(
                wrap(y1 - y0).abs() > 0.3,
                "{movement:?}: the camera went round with them: {y0} to {y1}"
            );
        }
    }

    #[test]
    fn under_character_based_movement_the_camera_turns_with_the_player_unless_a_button_is_held() {
        let mut k = MovementKeys::default();
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let _ = k.convert(Action::begin(a::TURN_LEFT), s);
        assert!(
            k.camera_turns_with_player(s),
            "a turning key carries it round"
        );
        k.buttons.0 = true;
        assert!(
            !k.camera_turns_with_player(s),
            "the left button holds it where the pointer put it"
        );
        k.buttons = (false, true);
        assert!(
            !k.camera_turns_with_player(s),
            "the right button steers: the keys step sideways"
        );
        k.buttons = (false, false);
        assert!(
            !k.camera_turns_with_player(camera(false)),
            "camera-based movement turns the player to the camera instead"
        );
        let _ = k.convert(Action::end(a::TURN_LEFT), s);
        assert!(!k.camera_turns_with_player(s), "nothing held");
    }

    #[test]
    fn under_character_based_movement_a_stick_pushed_across_turns_the_camera_but_a_sidestep_does_not(
    ) {
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let mut k = MovementKeys::default();
        let _ = k.stick(Some((-1.0, 0.0)), s);
        assert!(
            k.camera_turns_with_player(s),
            "a movement stick pushed across turns the player, the camera with them"
        );
        let _ = k.stick(None, s);
        assert!(!k.camera_turns_with_player(s), "let go");
        let _ = k.convert(Action::begin(a::STRAFE_LEFT), s);
        assert!(
            !k.camera_turns_with_player(s),
            "a sidestep key turns no one"
        );
    }

    #[test]
    fn moving_ahead_brings_the_camera_behind_under_character_based_movement_unless_it_is_held() {
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let still = (0.0, 0.0);
        let k = MovementKeys::default();
        assert!(k.camera_comes_behind_moving_ahead(s, true, still));
        assert!(
            !k.camera_comes_behind_moving_ahead(s, false, still),
            "not moving ahead"
        );
        assert!(
            !k.camera_comes_behind_moving_ahead(camera(false), true, still),
            "camera-based movement turns the player to the camera instead"
        );
        for buttons in [(true, false), (false, true), (true, true)] {
            let k = MovementKeys {
                buttons,
                ..MovementKeys::default()
            };
            assert!(
                !k.camera_comes_behind_moving_ahead(s, true, still),
                "{buttons:?}: a mouse button holds it"
            );
        }
        for look in [(0.6, 0.0), (0.0, -0.4)] {
            assert!(
                !k.camera_comes_behind_moving_ahead(s, true, look),
                "{look:?}: the look stick holds it"
            );
        }
    }

    #[test]
    fn the_run_walk_key_walks_while_held_and_its_repeats_do_nothing() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(
            ids(&k.convert(Action::begin(a::TOGGLE_RUN_WALK), s)),
            [(a::TOGGLE_RUN_WALK, true)]
        );
        assert!(k
            .convert(Action::repeat(a::TOGGLE_RUN_WALK, 1), s)
            .is_empty());
        assert!(k.walking);
        assert_eq!(
            ids(&k.convert(Action::end(a::TOGGLE_RUN_WALK), s)),
            [(a::TOGGLE_RUN_WALK, false)]
        );
        assert!(!k.walking);
        // A release with nothing held asks for nothing.
        assert!(k.convert(Action::end(a::TOGGLE_RUN_WALK), s).is_empty());
    }

    #[test]
    fn a_pad_s_walk_toggle_switches_at_each_press_and_the_key_s_release_ends_it() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(
            ids(&k.toggle_walk().into_iter().collect::<Vec<_>>()),
            [(a::TOGGLE_RUN_WALK, true)]
        );
        assert!(k.is_walking());
        assert_eq!(
            ids(&k.toggle_walk().into_iter().collect::<Vec<_>>()),
            [(a::TOGGLE_RUN_WALK, false)]
        );
        let _ = k.toggle_walk();
        assert_eq!(
            ids(&k.convert(Action::end(a::TOGGLE_RUN_WALK), s)),
            [(a::TOGGLE_RUN_WALK, false)]
        );
        assert!(!k.is_walking());
    }

    #[test]
    fn both_mouse_buttons_run_forward_while_held_and_do_not_stop_a_held_forward() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(ids(&k.mouse_run(true, s)), [(a::MOVE_FORWARD, true)]);
        assert!(k.held.heading(0.0, false).is_some_and(|h| near(h, 0.0)));
        assert_eq!(ids(&k.mouse_run(false, s)), [(a::MOVE_FORWARD, false)]);
        let c = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let _ = k.convert(Action::begin(a::MOVE_FORWARD), c);
        assert_eq!(ids(&k.mouse_run(true, c)), [(a::MOVE_FORWARD, true)]);
        assert!(k.mouse_run(false, c).is_empty(), "Forward still runs");
    }

    #[test]
    fn what_is_shown_eases_toward_where_it_is_set_at_the_same_pace_at_any_frame_rate() {
        let pivot = Vec3::new(10.0, 10.0, 1.5);
        let run = |steps: u32| {
            let mut c = OrbitCamera::default();
            c.place_behind(0.0);
            c.ease(pivot, 0.0);
            c.rotate(200.0, 0.0);
            c.zoom(-5.0);
            #[allow(clippy::cast_precision_loss)]
            let dt = 0.1 / steps as f32;
            for _ in 0..steps {
                c.ease(pivot, dt);
            }
            c
        };
        let (slow, fast) = (run(6), run(24));
        let (a, b) = (slow.shown.unwrap(), fast.shown.unwrap());
        assert!(
            near(a.yaw, b.yaw) && near(a.distance, b.distance),
            "{a:?} {b:?}"
        );
        assert!(a.yaw != slow.yaw, "partway there after a tenth of a second");
        assert!(a.distance > DEFAULT_DISTANCE && a.distance < slow.distance);
        // A jump of the point it looks at (a portal) is taken at once.
        let mut c = slow;
        c.ease(Vec3::new(100.0, 10.0, 1.5), 0.01);
        assert!(near(c.shown_pivot(Vec3::ZERO).x, 100.0));
    }

    #[test]
    fn it_comes_round_behind_a_player_the_game_turns_at_the_same_pace_at_any_frame_rate() {
        let behind = |fps: u32, seconds: f32, start: f32, heading: f32| {
            let mut c = OrbitCamera {
                yaw: start,
                ..OrbitCamera::default()
            };
            #[allow(clippy::cast_precision_loss)]
            let dt = 1.0 / fps as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            for _ in 0..(seconds * fps as f32).round() as u32 {
                c.ease_behind(heading, dt);
            }
            c.yaw
        };
        // A quarter turn: part of the way in a moment, the same at 60 and 240 a second.
        let moment = RECENTRE / 4.0;
        let (slow, fast) = (
            behind(60, moment, 0.0, 90.0),
            behind(240, moment, 0.0, 90.0),
        );
        assert!((slow - fast).abs() < 1e-3, "{slow} {fast}");
        let target = -std::f32::consts::FRAC_PI_2;
        assert!(slow < 0.0 && slow > target, "partway: {slow}");
        assert!(
            (behind(60, 4.0, 0.0, 90.0) - target).abs() < 1e-3,
            "behind in the end"
        );
        // Across south, the short way round rather than all the way back.
        let start = std::f32::consts::PI - 0.1;
        let after = behind(60, 0.1, start, 185.0);
        assert!(wrap(after - start).abs() < 0.2, "{start} to {after}");
    }

    #[test]
    fn it_follows_only_a_turn_the_game_makes_and_never_against_the_mouse_or_steering() {
        assert!(follows_behind(false, false, true));
        assert!(!follows_behind(false, true, true), "a mouse button held");
        assert!(!follows_behind(true, false, true), "the player steering");
        assert!(!follows_behind(false, false, false), "nothing turning them");
    }

    #[test]
    fn after_the_player_turns_it_goes_on_round_until_directly_behind_and_stops_for_a_hand() {
        // Set off to one side, then turned with the player: once the turning stops it still goes
        // on round until it is directly behind, at the same pace at any frame rate.
        let settle = |fps: u32, seconds: f32| {
            let mut c = OrbitCamera::default();
            c.place_behind(0.0);
            c.rotate(-200.0, 0.0);
            c.turn_with_player(30.0);
            #[allow(clippy::cast_precision_loss)]
            let dt = 1.0 / fps as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            for _ in 0..(seconds * fps as f32).round() as u32 {
                c.settle_behind(30.0, dt);
            }
            c
        };
        let behind = yaw_of_heading(30.0);
        let moment = RECENTRE / 4.0;
        let (slow, fast) = (settle(60, moment), settle(240, moment));
        assert!(
            (slow.yaw - fast.yaw).abs() < 1e-3,
            "{} {}",
            slow.yaw,
            fast.yaw
        );
        assert!(
            slow.settling_behind && wrap(behind - slow.yaw).abs() > SETTLED,
            "on its way"
        );
        let done = settle(60, 5.0);
        assert!(!done.settling_behind, "settled");
        assert!(near(done.yaw, behind), "directly behind: {}", done.yaw);
        // Turned by hand meanwhile, it stays where the hand put it.
        let mut c = OrbitCamera::default();
        c.place_behind(0.0);
        c.turn_with_player(30.0);
        c.rotate(50.0, 0.0);
        let there = c.yaw;
        c.settle_behind(30.0, 1.0);
        assert!(near(c.yaw, there), "the hand wins");
        // So do the look keys.
        let mut c = OrbitCamera::default();
        c.turn_with_player(30.0);
        c.turn_held(true, false, false, false, 0.1);
        assert!(!c.settling_behind);
        // And the look stick.
        let mut c = OrbitCamera::default();
        c.turn_with_player(30.0);
        c.stick = (0.5, 0.0);
        c.turn_stick(0.1);
        assert!(!c.settling_behind);
    }

    /// A camera set `off` degrees round from directly behind a player facing north and shown
    /// there, coming round behind them under `settings` at `fps` frames a second for two seconds:
    /// how far round from directly behind it is shown each frame, in degrees.
    fn coming_round(settings: OrbitSettings, fps: u32, off: f32) -> Vec<f32> {
        let mut c = OrbitCamera::default();
        c.apply_settings(settings);
        c.place_behind(off);
        c.ease(Vec3::ZERO, 0.0);
        c.turn_with_player(0.0);
        #[allow(clippy::cast_precision_loss)]
        let dt = 1.0 / fps as f32;
        (0..fps * 2)
            .map(|_| {
                c.settle_behind(0.0, dt);
                c.ease(Vec3::ZERO, dt);
                (c.facing_degrees() + 540.0).rem_euclid(360.0) - 180.0
            })
            .collect()
    }

    /// The seconds from the start until it is shown within a degree of directly behind for good.
    #[allow(clippy::cast_precision_loss)]
    fn round_in(frames: &[f32], fps: u32) -> f32 {
        let n = frames
            .iter()
            .rposition(|o| o.abs() >= 1.0)
            .map_or(0, |i| i + 1);
        (n + 1) as f32 / fps as f32
    }

    #[test]
    fn off_to_one_side_it_comes_round_behind_the_player_in_about_a_fifth_of_a_second_never_past() {
        for fps in [60, 240] {
            // From a quarter turn it takes from 0.15 to 0.25 seconds; from less, less.
            for (off, soonest) in [(30.0, 0.0), (90.0, 0.15), (179.0, 0.0), (-90.0, 0.15)] {
                let f = coming_round(OrbitSettings::default(), fps, off);
                let t = round_in(&f, fps);
                assert!(
                    (soonest..=0.25).contains(&t),
                    "{fps} fps, {off} degrees off: round within a degree in {t} s"
                );
                // It never passes directly behind, nor turns back.
                let side = f[0].signum();
                assert!(
                    f.iter().all(|o| o * side >= 0.0)
                        && f.windows(2).all(|w| w[1].abs() <= w[0].abs() + 1e-4),
                    "{fps} fps, {off} degrees off: never past behind: {f:?}"
                );
                let last = f.last().expect("frames").abs();
                assert!(last < 1e-3, "{fps} fps: directly behind: {last}");
            }
            // It sets off smoothly and gathers pace rather than jumping at the start.
            let f = coming_round(OrbitSettings::default(), fps, 90.0);
            let steps: Vec<f32> = std::iter::once(90.0 - f[0].abs())
                .chain(f.windows(2).map(|w| w[0].abs() - w[1].abs()))
                .collect();
            let most = steps.iter().copied().fold(0.0, f32::max);
            assert!(
                steps[0] < most * 0.6,
                "{fps} fps: its first step {} against its largest {most}",
                steps[0]
            );
        }
    }

    #[test]
    fn it_comes_round_behind_the_same_way_at_any_frame_rate() {
        for recentre in [RECENTRE, 0.6] {
            let s = OrbitSettings {
                recentre,
                ..OrbitSettings::default()
            };
            let (f30, f60, f240) = (
                coming_round(s, 30, 90.0),
                coming_round(s, 60, 90.0),
                coming_round(s, 240, 90.0),
            );
            // Where each is shown at every thirtieth of a second.
            for (i, at30) in f30.iter().enumerate() {
                let (at60, at240) = (f60[i * 2 + 1], f240[i * 8 + 7]);
                assert!(
                    (at30 - at60).abs() < 0.01 && (at30 - at240).abs() < 0.01,
                    "{recentre} s, frame {i}: {at30} {at60} {at240}"
                );
            }
        }
    }

    #[test]
    fn how_quickly_it_comes_round_is_set_from_at_once_to_a_second() {
        let set = |recentre: f32| OrbitSettings {
            recentre,
            ..OrbitSettings::default()
        };
        assert!((OrbitSettings::default().recentre - RECENTRE).abs() < 1e-6);
        // At once: directly behind from the first frame.
        for fps in [60, 240] {
            let f = coming_round(set(0.0), fps, 90.0);
            assert!(f.iter().all(|o| o.abs() < 1e-3), "{fps} fps: {:?}", &f[..4]);
        }
        // Slowest: a second.
        let (_, slowest) = limits::RECENTRE;
        for fps in [60, 240] {
            let f = coming_round(set(slowest), fps, 90.0);
            let t = round_in(&f, fps);
            assert!(
                (0.9..=1.05).contains(&t),
                "{fps} fps: round in {t} s at the slowest"
            );
            assert!(
                f[fps as usize / 4].abs() > 30.0,
                "{fps} fps: still well off after a quarter of a second: {}",
                f[fps as usize / 4]
            );
        }
        // Between, in the time set.
        let t = |recentre: f32| round_in(&coming_round(set(recentre), 240, 90.0), 240);
        assert!(
            (t(0.5) - 2.5 * t(0.2)).abs() < 0.01,
            "{} {}",
            t(0.5),
            t(0.2)
        );
        // Held to its range, a value that is not a number taking the default.
        assert!(set(-1.0).held_to_ranges().recentre.abs() < 1e-6);
        assert!((set(5.0).held_to_ranges().recentre - slowest).abs() < 1e-6);
        assert!((set(f32::NAN).held_to_ranges().recentre - RECENTRE).abs() < 1e-6);
    }

    #[test]
    fn swinging_round_it_stops_directly_behind_when_the_player_turns_toward_it() {
        let mut c = OrbitCamera::default();
        c.place_behind(90.0);
        c.ease(Vec3::ZERO, 0.0);
        c.turn_with_player(0.0);
        let dt = 1.0 / 240.0;
        for _ in 0..12 {
            c.settle_behind(0.0, dt);
            c.ease(Vec3::ZERO, dt);
        }
        // Swinging hard, it is brought nearly round by the player's facing changing under it.
        let at = c.facing_degrees();
        assert!(at > 30.0 && at < 60.0, "partway: {at}");
        let facing = at - 0.5;
        for _ in 0..240 {
            c.settle_behind(facing, dt);
            c.ease(Vec3::ZERO, dt);
            let off = c.facing_degrees() - facing;
            assert!(off > -1e-3, "never past behind: {off}");
        }
        assert!((c.facing_degrees() - facing).abs() < 1e-3);
    }

    #[test]
    fn turned_by_hand_mid_swing_its_next_swing_sets_off_from_still() {
        let dt = 1.0 / 240.0;
        let quarter_off = || {
            let mut c = OrbitCamera::default();
            c.place_behind(90.0);
            c.ease(Vec3::ZERO, 0.0);
            c
        };
        let first_step = |mut c: OrbitCamera| {
            let before = c.facing_degrees();
            c.turn_with_player(0.0);
            c.settle_behind(0.0, dt);
            c.ease(Vec3::ZERO, dt);
            before - c.facing_degrees()
        };
        let mut c = quarter_off();
        c.turn_with_player(0.0);
        for _ in 0..12 {
            c.settle_behind(0.0, dt);
            c.ease(Vec3::ZERO, dt);
        }
        // Swinging hard, it is turned back a quarter round by hand, and shown there.
        let back = (90.0 - c.facing_degrees()).to_radians() / c.settings.mouse_turn;
        c.rotate(back, 0.0);
        for _ in 0..240 {
            c.ease(Vec3::ZERO, dt);
        }
        assert!((c.facing_degrees() - 90.0).abs() < 1e-3);
        let (again, fresh) = (first_step(c), first_step(quarter_off()));
        assert!(
            (again - fresh).abs() < 1e-3,
            "it sets off as a camera that never swung: {again} against {fresh} degrees"
        );
    }

    #[test]
    fn turned_with_the_player_it_keeps_its_place_behind_them_without_lagging() {
        let mut c = OrbitCamera::default();
        c.place_behind(0.0);
        c.ease(Vec3::ZERO, 0.0);
        c.turn_with_player(90.0);
        assert!(near(c.movement_heading(false), 90.0));
        assert!(near(c.shown.unwrap().yaw, c.yaw), "shown turned at once");
    }

    #[test]
    fn a_look_stick_turns_it_while_held_faster_the_further_it_is_pushed_and_each_axis_reverses() {
        let turned = |stick: (f32, f32), settings: OrbitSettings| {
            let mut c = OrbitCamera {
                settings,
                ..OrbitCamera::default()
            };
            c.place_behind(0.0);
            c.stick = stick;
            for _ in 0..10 {
                c.turn_stick(0.01);
            }
            c
        };
        let plain = OrbitSettings::default();
        let right = turned((1.0, 0.0), plain);
        assert!(
            near(
                right.movement_heading(false),
                (STICK_TURN * 0.1).to_degrees()
            ),
            "pushed right it looks right at its full rate: {}",
            right.movement_heading(false)
        );
        let half = turned((0.5, 0.0), plain);
        assert!(near(
            half.movement_heading(false),
            (STICK_TURN * 0.05).to_degrees()
        ));
        let up = turned((0.0, 1.0), plain);
        assert!(
            near(up.pitch, DEFAULT_PITCH + STICK_TILT * 0.1),
            "up looks up"
        );
        let still = turned((0.0, 0.0), plain);
        assert!(near(still.yaw, 0.0) && near(still.pitch, DEFAULT_PITCH));
        let reversed = OrbitSettings {
            reverse_x: true,
            reverse_y: true,
            ..plain
        };
        assert!(turned((1.0, 0.0), reversed).movement_heading(false) > 270.0);
        assert!(turned((0.0, 1.0), reversed).pitch < DEFAULT_PITCH);
        // It stops at the tilt's limits, as the pointer does.
        let mut c = OrbitCamera {
            stick: (0.0, 1.0),
            ..OrbitCamera::default()
        };
        c.turn_stick(10.0);
        assert!(near(c.pitch, PITCH_MAX));
    }

    #[test]
    fn under_camera_based_movement_a_pushed_stick_runs_the_player_the_way_it_points() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(
            ids(&k.stick(Some((0.0, 1.0)), s)),
            [(a::MOVE_FORWARD, true)]
        );
        assert!(!k.is_walking());
        // Turned, it keeps running; the way the player faces follows the stick against the
        // camera, stepping sideways or not.
        assert!(k.stick(Some((1.0, 0.0)), s).is_empty());
        assert!(near(k.held.heading(90.0, false).unwrap(), 180.0));
        assert!(near(k.held.heading(0.0, true).unwrap(), 90.0));
        assert!(k
            .stick(
                Some((
                    -std::f32::consts::FRAC_1_SQRT_2,
                    -std::f32::consts::FRAC_1_SQRT_2
                )),
                s
            )
            .is_empty());
        assert!(near(k.held.heading(0.0, false).unwrap(), 225.0));
        // A key held decides over the stick.
        k.held.forward = true;
        assert!(near(k.held.heading(0.0, false).unwrap(), 0.0));
        k.held.forward = false;
        assert_eq!(ids(&k.stick(None, s)), [(a::MOVE_FORWARD, false)]);
        assert_eq!(k.held.heading(0.0, false), None);
    }

    #[test]
    fn a_stick_pushed_even_a_little_runs_unless_the_run_walk_key_has_the_player_walking() {
        let mut k = MovementKeys::default();
        let s = camera(false);
        assert_eq!(
            ids(&k.stick(Some((0.0, 0.1)), s)),
            [(a::MOVE_FORWARD, true)],
            "a little push runs at once"
        );
        assert!(!k.is_walking());
        assert!(k.stick(Some((0.0, 1.0)), s).is_empty());
        assert_eq!(ids(&k.stick(None, s)), [(a::MOVE_FORWARD, false)]);
        // The run/walk key's walk stays, whatever the stick does.
        let _ = k.convert(Action::begin(a::TOGGLE_RUN_WALK), s);
        assert!(k.is_walking());
        assert_eq!(
            ids(&k.stick(Some((0.0, 1.0)), s)),
            [(a::MOVE_FORWARD, true)]
        );
        assert!(k.is_walking());
    }

    #[test]
    fn under_character_based_movement_a_stick_stands_in_for_the_movement_keys() {
        let mut k = MovementKeys::default();
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        assert_eq!(
            ids(&k.stick(Some((0.0, 1.0)), s)),
            [(a::MOVE_FORWARD, true)]
        );
        assert_eq!(
            ids(&k.stick(Some((0.9, 0.0)), s)),
            [(a::MOVE_FORWARD, false), (a::TURN_RIGHT, true)]
        );
        assert!(
            k.held.right && !k.held.forward,
            "noted, so the camera turns with the player"
        );
        assert_eq!(
            ids(&k.stick(Some((-0.7, -0.7)), s)),
            [
                (a::MOVE_BACKWARD, true),
                (a::TURN_LEFT, true),
                (a::TURN_RIGHT, false)
            ]
        );
        assert!(k.stick(Some((0.1, 0.1)), s).iter().all(|e| !e.is_start()));
        assert_eq!(
            k.held,
            HeldMovement::default(),
            "inside the engage it holds nothing"
        );
        assert_eq!(
            ids(&k.stick(Some((0.0, 0.45)), s)),
            [(a::MOVE_FORWARD, true)]
        );
    }

    #[test]
    fn while_a_spell_is_cast_the_stick_goes_the_way_the_keys_go() {
        for movement in MovementMode::ALL {
            let s = OrbitSettings {
                movement,
                ..OrbitSettings::default()
            };
            let mut keys = MovementKeys::default();
            let _ = keys.set_casting(true, s);
            assert!(keys.locked());
            // Pushed back and left: backing up, and stepping left or, the keys being the game's
            // own, turning left.
            let (side, other) = if movement.by_character() {
                (a::TURN_LEFT, a::STRAFE_LEFT)
            } else {
                (a::STRAFE_LEFT, a::TURN_LEFT)
            };
            let asked = keys.stick(Some((-0.9, -0.9)), s);
            let begun: Vec<_> = asked
                .iter()
                .filter(|e| e.is_start())
                .map(|e| e.id)
                .collect();
            assert!(begun.contains(&a::MOVE_BACKWARD), "{movement:?}: {asked:?}");
            assert!(begun.contains(&side), "{movement:?}: {asked:?}");
            assert!(!begun.contains(&other), "{movement:?}: {asked:?}");
            // Let go: what was begun ends.
            let ended: Vec<_> = keys
                .stick(None, s)
                .iter()
                .filter(|e| !e.is_start())
                .map(|e| e.id)
                .collect();
            assert!(ended.contains(&a::MOVE_BACKWARD) && ended.contains(&side));
        }
    }

    fn begun(asked: &[pyreal_client_contract::actions::Action]) -> Vec<ActionId> {
        asked
            .iter()
            .filter(|e| e.is_start())
            .map(|e| e.id)
            .collect()
    }

    fn ended(asked: &[pyreal_client_contract::actions::Action]) -> Vec<ActionId> {
        asked
            .iter()
            .filter(|e| !e.is_start())
            .map(|e| e.id)
            .collect()
    }

    #[test]
    fn the_mouse_dragged_with_the_right_button_while_a_spell_is_cast_turns_the_player_and_the_camera(
    ) {
        for movement in MovementMode::ALL {
            let s = OrbitSettings {
                movement,
                ..OrbitSettings::default()
            };
            let mut k = MovementKeys::default();
            let _ = k.set_casting(true, s);
            k.buttons.1 = true;
            assert!(k.mouse_turns_player());
            // Dragged right: the game's own turn right, pressed afresh, the camera following.
            assert_eq!(
                begun(&k.cast_mouse(12.0, 1.0 / 60.0)),
                [a::TURN_RIGHT],
                "{movement:?}"
            );
            assert!(k.camera_turns_with_player(s));
            assert_eq!(k.facing(s, 123.0), None, "not faced where the camera looks");
            // Held still: the turn is kept a moment, then ends.
            let mut asked = Vec::new();
            for _ in 0..30 {
                asked.extend(k.cast_mouse(0.0, 1.0 / 60.0));
            }
            assert_eq!(ended(&asked), [a::TURN_RIGHT]);
            // Backing up and stepping left meanwhile, as the keys do through a cast.
            let mut asked = k.convert(Action::begin(a::MOVE_BACKWARD), s);
            asked.extend(k.convert(Action::begin(a::TURN_LEFT), s));
            let b = begun(&asked);
            assert!(
                b.contains(&a::MOVE_BACKWARD) && b.contains(&a::STRAFE_LEFT),
                "{movement:?}: {asked:?}"
            );
            assert!(!b.contains(&a::TURN_LEFT));
            // Dragged left again with the keys held: a turn left as well.
            assert_eq!(begun(&k.cast_mouse(-9.0, 1.0 / 60.0)), [a::TURN_LEFT]);
            // The button let go: the turn ends.
            k.buttons.1 = false;
            assert_eq!(ended(&k.cast_mouse(0.0, 1.0 / 60.0)), [a::TURN_LEFT]);
        }
    }

    #[test]
    fn outside_a_cast_the_right_button_and_the_look_stick_do_as_they_did() {
        let s = OrbitSettings::default();
        let mut k = MovementKeys::default();
        k.buttons.1 = true;
        assert!(!k.mouse_turns_player());
        assert!(
            k.cast_mouse(30.0, 1.0 / 60.0).is_empty(),
            "the mouse turns the camera"
        );
        assert!(
            k.cast_turn(1.0).is_empty(),
            "nor does the stick turn the player"
        );
        assert!(!k.camera_turns_with_player(s));
    }

    #[test]
    fn the_look_stick_while_a_spell_is_cast_turns_the_player_in_either_movement() {
        for movement in MovementMode::ALL {
            let s = OrbitSettings {
                movement,
                ..OrbitSettings::default()
            };
            let mut k = MovementKeys::default();
            let _ = k.set_casting(true, s);
            assert_eq!(begun(&k.cast_turn(-0.8)), [a::TURN_LEFT]);
            assert!(k.camera_turns_with_player(s));
            assert!(k.cast_turn(-0.9).is_empty(), "held");
            assert_eq!(ended(&k.cast_turn(0.0)), [a::TURN_LEFT]);
        }
    }

    #[test]
    fn a_turn_through_a_cast_refused_again_and_again_as_too_busy_is_kept_until_the_cast_ends() {
        // The recorded run: the cast key pressed over and over through a cast, each refused at
        // once as too busy, the turn the mouse began going on all through it.
        let s = OrbitSettings::default();
        let mut world = pyreal_client_model::World::new();
        let mut k = MovementKeys::default();
        // A cast asked for, as the cast path marks it.
        let ask = |w: &mut pyreal_client_model::World| {
            w.magic.casts_unanswered += 1;
            w.magic.casting = true;
        };
        ask(&mut world);
        let _ = k.set_casting(world.magic.casting, s);
        k.buttons.1 = true;
        assert_eq!(begun(&k.cast_mouse(10.0, 1.0 / 60.0)), [a::TURN_RIGHT]);
        for _ in 0..8 {
            // Asked for again, and refused at once as too busy.
            ask(&mut world);
            world.use_done(0x1d);
            let asked = k.set_casting(world.magic.casting, s);
            assert!(ended(&asked).is_empty(), "nothing let go: {asked:?}");
            assert!(k.locked());
            assert!(
                k.cast_mouse(10.0, 1.0 / 60.0).is_empty(),
                "the turn goes on"
            );
        }
        world.use_done(0);
        let _ = k.set_casting(world.magic.casting, s);
        k.buttons.1 = false;
        assert_eq!(
            ended(&k.cast_mouse(0.0, 1.0 / 60.0)),
            [a::TURN_RIGHT],
            "over with the cast"
        );
    }

    /// One frame of a body the mouse steers under character-based movement: the game's own
    /// turning and forward commands, the animation the body plays, how far through it and how
    /// many frames its cycle has, the way the body is drawn facing, and whether physics ticked.
    #[derive(Debug, Clone, Copy)]
    struct SteerFrame {
        turn: pyreal_animation::MotionCommand,
        forward: pyreal_animation::MotionCommand,
        anim: u32,
        frame: f64,
        cycle: f64,
        drawn: f32,
        ticked: bool,
    }

    /// A body standing (or running, `running`) at `fps` under character-based movement, steered
    /// for `seconds` by the mouse dragged across at `pace` units a second with the right button
    /// held, the mouse reporting whole units as they add up. Each frame is run as the runtime
    /// runs it: the mouse read, the player faced where the camera looks, then the body and the
    /// camera stepped and the parts placed.
    fn steered(fps: f64, running: bool, pace: f32, seconds: f64) -> Vec<SteerFrame> {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        c.camera.orbit_active = true;
        c.camera.orbit.apply_settings(s);
        c.drawn_between_ticks = true;
        let block = c.position().cell.landblock();
        let block = (i32::from(block.x()), i32::from(block.y()));
        let mut keys = MovementKeys::default();
        let mut t = 10.0;
        let mut frame = |c: &mut crate::character::Character, keys: &MovementKeys, dx: i32| {
            t += 1.0 / fps;
            c.camera.mouse_look(dx, 0, pyreal_primitives::LocalTime(t));
            if c.camera.orbit.placed {
                c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
                let face = keys.facing(s, c.camera.orbit.movement_heading(false));
                if keys.buttons.1 {
                    c.camera.orbit.let_go_of_player();
                }
                c.camera.orbit.follow_behind =
                    keys.camera_follows_game_turn(face, c.is_moving_to());
                if let Some(face) = face {
                    c.face_heading(face);
                }
            }
            let ticked = c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / fps,
            );
            let space = c.set_viewer_block(block);
            c.place_parts(space);
            let d = c.driver();
            let seq = &d.sequence;
            let (anim, at, cycle) = seq.curr().map_or((0, 0.0, 0.0), |i| {
                let n = &seq.nodes()[i];
                let cycle = f64::from((n.high_frame - n.low_frame).abs() + 1);
                (n.anim_id.0, seq.frame_number(), cycle)
            });
            let st = &d.movement.interp.interpreted_state;
            SteerFrame {
                turn: st.turn_command,
                forward: st.forward_command,
                anim,
                frame: at,
                cycle,
                drawn: pyreal_animation::frame::get_heading(&c.position().frame) + c.drawn_turn(),
                ticked,
            }
        };
        for _ in 0..60 {
            frame(&mut c, &keys, 0);
        }
        if running {
            c.input.forward = true;
            c.input.run = true;
            for _ in 0..200 {
                frame(&mut c, &keys, 0);
            }
        }
        // The right button goes down: nothing is asked of the game for it.
        keys.buttons.1 = true;
        assert!(keys.mouse_run(false, s).is_empty() && keys.steering_changed(s).is_empty());
        #[allow(clippy::cast_possible_truncation)]
        let dt = (1.0 / fps) as f32;
        let mut owed = 0.0_f32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = (seconds * fps).round() as usize;
        (0..n)
            .map(|_| {
                owed += pace * dt;
                let whole = owed.floor();
                owed -= whole;
                #[allow(clippy::cast_possible_truncation)]
                frame(&mut c, &keys, whole as i32)
            })
            .collect()
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn a_body_the_mouse_steers_plays_on_and_is_drawn_turning_its_way_every_frame_never_back() {
        // 600 mouse units a second, reported whole: two or three a frame at 240 frames a second.
        let pace = 600.0;
        for (fps, running) in [(240.0, false), (240.0, true), (60.0, false), (60.0, true)] {
            let f = steered(fps, running, pace, 1.0);
            // The mouse turns the body itself: the game is asked for no turn, and the animation
            // it was playing plays on at its pace, never begun again.
            assert!(
                f.iter()
                    .all(|r| r.turn == pyreal_animation::MotionCommand::NONE),
                "{fps} fps, running {running}: no turn asked of the game"
            );
            assert!(
                f.iter()
                    .all(|r| r.anim == f[0].anim && r.forward == f[0].forward),
                "{fps} fps, running {running}: one animation throughout"
            );
            let ticks: Vec<&SteerFrame> = f.iter().filter(|r| r.ticked).collect();
            let played: Vec<f64> = ticks
                .windows(2)
                .map(|w| (w[1].frame - w[0].frame).rem_euclid(w[1].cycle))
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let mean = played.iter().sum::<f64>() / played.len() as f64;
            assert!(
                mean > 0.0 && played.iter().all(|p| (p - mean).abs() < mean * 0.5),
                "{fps} fps, running {running}: the animation goes on at its pace: {played:?}"
            );
            // Each frame the body is drawn turned the mouse's way by the mouse's own turn, never
            // turned back by a tick: a mouse unit turns the camera `mouse_turn` radians.
            #[allow(clippy::cast_possible_truncation)]
            let most =
                (pace / fps as f32).ceil() * OrbitSettings::default().mouse_turn.to_degrees();
            let steps: Vec<f32> = f
                .windows(2)
                .map(|w| (w[1].drawn - w[0].drawn + 540.0).rem_euclid(360.0) - 180.0)
                .collect();
            assert!(
                steps.iter().all(|d| *d > 0.0 && *d <= most + 1e-3),
                "{fps} fps, running {running}: drawn turning a little every frame, never back: \
                 {steps:?}"
            );
        }
    }

    /// A drag of `pace` mouse units a second for half a second at `fps` frames a second, the
    /// mouse reporting whole units as they add up: the turns asked for, frame by frame.
    fn drag(fps: f32, pace: f32) -> Vec<Vec<ActionId>> {
        let s = OrbitSettings::default();
        let mut k = MovementKeys::default();
        let _ = k.set_casting(true, s);
        k.buttons.1 = true;
        let dt = 1.0 / fps;
        let mut owed = 0.0_f32;
        let mut frames = Vec::new();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        for _ in 0..(fps / 2.0) as usize {
            owed += pace * dt;
            let whole = owed.floor();
            owed -= whole;
            let asked = k.cast_mouse(whole, dt);
            frames.push(asked.iter().map(|e| e.id).collect());
        }
        frames
    }

    #[test]
    fn a_slow_drag_turns_the_player_steadily_at_a_low_frame_rate_and_at_a_high_one() {
        for fps in [30.0, 300.0] {
            // 120 units a second: at 300 frames a second, under one unit a frame.
            let frames = drag(fps, 120.0);
            let asked: Vec<&ActionId> = frames.iter().flatten().collect();
            assert_eq!(
                asked,
                [&a::TURN_RIGHT],
                "{fps} fps: one turn, begun once and held"
            );
        }
        // Barely moved: no turn.
        assert!(drag(300.0, 10.0).iter().all(Vec::is_empty));
    }

    #[test]
    fn the_right_button_steers_the_player_except_while_the_game_turns_them_and_the_camera_turns_with_them(
    ) {
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let mut k = MovementKeys::default();
        k.buttons.1 = true;
        assert_eq!(k.facing(s, 90.0), Some(90.0), "the mouse steers");
        assert!(!k.camera_turns_with_player(s));
        assert!(!k.set_moved_by_game(true, s));
        assert_eq!(k.facing(s, 90.0), None, "the game's turn is left to finish");
        assert!(
            k.camera_turns_with_player(s),
            "the camera goes round with the player as the game turns them"
        );
        assert!(!k.set_moved_by_game(true, s), "not over yet");
        assert!(
            k.set_moved_by_game(false, s),
            "over, under the mouse's steering"
        );
        assert_eq!(k.facing(s, 90.0), Some(90.0), "and the mouse steers on");
        assert!(!k.set_moved_by_game(false, s), "it ends once");
        // Without the button the game's turn is left alone as it always was, and the camera
        // comes round behind as it always did.
        k.buttons.1 = false;
        assert!(!k.set_moved_by_game(true, s));
        assert_eq!(k.facing(s, 90.0), None);
        assert!(!k.camera_turns_with_player(s));
        assert!(k.camera_follows_game_turn(k.facing(s, 90.0), true));
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn with_the_right_button_held_the_game_turns_the_player_and_the_mouse_steers_on_from_there() {
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let s = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        c.camera.orbit_active = true;
        c.camera.orbit.apply_settings(s);
        c.drawn_between_ticks = true;
        let mut keys = MovementKeys::default();
        keys.buttons.1 = true;
        let mut t = 10.0;
        // One frame as the runtime runs it: the keys read, the player faced, the body and then
        // the camera stepped.
        let mut frame = |c: &mut crate::character::Character, keys: &mut MovementKeys| {
            t += 1.0 / 60.0;
            if c.camera.orbit.placed {
                if keys.set_moved_by_game(c.is_moving_to(), s) {
                    let rest = -c.camera.drawn_turn;
                    c.camera.orbit.turn_on(rest);
                }
                c.camera.orbit_turns_with_player = keys.camera_turns_with_player(s);
                c.camera.orbit.let_go_of_player();
                let face = keys.facing(s, c.camera.orbit.movement_heading(false));
                c.camera.orbit.follow_behind =
                    keys.camera_follows_game_turn(face, c.is_moving_to());
                if let Some(face) = face {
                    c.face_heading(face);
                }
            }
            c.update(pyreal_primitives::LocalTime(t));
            c.update_camera(
                crate::camera::CameraInput::default(),
                pyreal_primitives::LocalTime(t),
                1.0 / 60.0,
            );
        };
        for _ in 0..60 {
            frame(&mut c, &mut keys);
        }
        let heading = |c: &crate::character::Character| {
            pyreal_animation::frame::get_heading(&c.position().frame)
        };
        let off = |a: f32, b: f32| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs();
        let start = heading(&c);
        assert!(off(c.camera.orbit.movement_heading(false), start) < 0.5);
        // The game turns the player a quarter round, toward something they fight.
        let target = (start + 90.0).rem_euclid(360.0);
        c.turn_to_heading(target);
        assert!(c.is_moving_to());
        let mut frames = 0;
        while c.is_moving_to() {
            frame(&mut c, &mut keys);
            frames += 1;
            assert!(
                frames < 600,
                "the game's turn never finishes: {} against {target}",
                heading(&c)
            );
        }
        assert!(
            off(heading(&c), target) < 0.1,
            "turned to {target}: {}",
            heading(&c)
        );
        // The mouse steers on from there: the player stays as the game turned them, the camera
        // behind them.
        for _ in 0..120 {
            frame(&mut c, &mut keys);
        }
        assert!(
            off(heading(&c), target) < 0.1,
            "still facing {target}: {}",
            heading(&c)
        );
        assert!(
            off(c.camera.orbit.movement_heading(false), target) < 0.1,
            "the camera behind them: {}",
            c.camera.orbit.movement_heading(false)
        );
    }

    /// However steep the ground, the lean never carries the eye over the player's head: it stays
    /// on the side it was and keeps looking the way it did.
    #[test]
    fn the_lean_never_carries_the_eye_over_the_top() {
        use pyreal_primitives::frame::V3 as _;
        let pivot = Vec3::new(0.0, 0.0, 1.5);
        for pitch in [
            PITCH_MIN,
            limits::PITCH_MIN.0,
            PITCH_MAX,
            limits::PITCH_MAX.1,
        ] {
            let mut c = OrbitCamera {
                pitch,
                ..OrbitCamera::default()
            };
            c.place_behind(0.0);
            c.pitch = pitch;
            let eye = c.eye(pivot);
            let before = eye.origin.sub(pivot);
            for deg in [-40.0f32, -20.0, -13.0, -5.0, 5.0, 13.0, 20.0, 40.0] {
                let r = deg.to_radians();
                c.slope = Some(Vec3::new(
                    0.0,
                    pyreal_primitives::num::math::cosf(r),
                    pyreal_primitives::num::math::sinf(r),
                ));
                let leaned = c.leaned_eye(eye, pivot, 0.0);
                let away = leaned.origin.sub(pivot);
                assert!(
                    away.y * before.y > 0.0,
                    "pitch {pitch}, lean {deg} degrees: the eye went over, {before:?} -> {away:?}"
                );
                let look = pyreal_primitives::frame::get_vector_heading(&leaned);
                assert!(
                    look.y > 0.0,
                    "pitch {pitch}, lean {deg} degrees: the view turned round, {look:?}"
                );
            }
        }
    }

    #[test]
    fn zooming_in_from_the_closest_distance_goes_to_the_eyes_and_out_comes_back_to_it() {
        let mut c = OrbitCamera::default();
        c.zoom(100.0);
        assert!(
            near(c.distance, MIN_DISTANCE) && !c.first_person,
            "first the closest distance"
        );
        c.pitch = -0.4;
        c.zoom(1.0);
        assert!(c.first_person, "one more notch goes to the eyes");
        assert!(near(c.set_distance(), 0.0));
        assert!(
            near(c.pitch, 0.0),
            "looking level, as the original game's view did"
        );
        c.zoom(1.0);
        assert!(c.first_person, "closer than the eyes is nowhere");
        c.zoom(-1.0);
        assert!(!c.first_person, "a notch out leaves the eyes");
        assert!(near(c.distance, MIN_DISTANCE), "at the closest distance");
        assert!(near(c.pitch, -0.4), "with the tilt it had");
        c.zoom(-1.0);
        assert!(
            near(c.distance, MIN_DISTANCE + ZOOM_STEP),
            "and on out from there"
        );
    }

    #[test]
    fn reset_view_leaves_the_eyes_for_the_starting_distance_and_tilt_and_comes_round_behind() {
        let mut c = OrbitCamera::default();
        c.place_behind(0.0);
        c.zoom(100.0);
        c.zoom(1.0);
        c.rotate(400.0, 0.0);
        assert!(c.first_person);
        c.reset_view();
        assert!(!c.first_person);
        assert!(near(c.distance, DEFAULT_DISTANCE) && near(c.pitch, DEFAULT_PITCH));
        for _ in 0..300 {
            c.settle_behind(0.0, 1.0 / 60.0);
        }
        assert!(
            wrap(c.yaw - yaw_of_heading(0.0)).abs() < 1e-3,
            "behind: {}",
            c.yaw
        );
    }

    #[test]
    fn with_first_person_turned_off_zooming_in_stops_at_the_closest_distance() {
        let mut c = OrbitCamera::default();
        c.apply_settings(OrbitSettings {
            first_person: false,
            ..OrbitSettings::default()
        });
        c.zoom(100.0);
        c.zoom(1.0);
        c.start_zoom(true);
        c.step_zoom(1.0);
        assert!(!c.first_person && near(c.distance, MIN_DISTANCE));
        // Turned off while at the eyes, it comes back out.
        let mut c = OrbitCamera::default();
        c.set_first_person(true);
        assert!(c.first_person);
        c.apply_settings(OrbitSettings {
            first_person: false,
            ..OrbitSettings::default()
        });
        assert!(!c.first_person && near(c.distance, MIN_DISTANCE));
    }

    #[test]
    fn the_way_to_the_eyes_and_back_is_eased_and_the_same_at_any_frame_rate() {
        let shares = |fps: u32| {
            let mut c = OrbitCamera::default();
            c.zoom(100.0);
            let dt = 1.0 / f32::from(u16::try_from(fps).expect("small"));
            c.ease(Vec3::ZERO, dt);
            c.zoom(1.0);
            let mut out = Vec::new();
            for _ in 0..fps / 2 {
                c.ease(Vec3::ZERO, dt);
                out.push(c.first_person_share());
            }
            out
        };
        let slow = shares(30);
        let fast = shares(120);
        assert!(
            slow.windows(2).all(|w| w[1] >= w[0]),
            "it only goes in: {slow:?}"
        );
        assert!(slow[0] < 0.5, "not at once: {slow:?}");
        assert!(
            slow[slow.len() - 1] > 0.97,
            "there within half a second: {slow:?}"
        );
        assert!(
            (slow[slow.len() - 1] - fast[fast.len() - 1]).abs() < 0.02,
            "the same at any frame rate"
        );
        // At the eyes the tilt reaches nearly straight up and down; behind they keep the settings'.
        let mut c = OrbitCamera::default();
        c.set_first_person(true);
        c.rotate(0.0, -1000.0);
        assert!(near(c.pitch, FIRST_PERSON_PITCH));
        c.set_first_person(false);
        assert!(c.pitch <= PITCH_MAX);
        c.rotate(0.0, -1000.0);
        assert!(near(c.pitch, PITCH_MAX));
    }

    #[test]
    fn standing_at_the_point_it_looks_at_it_does_not_lean() {
        let mut c = OrbitCamera::default();
        c.set_first_person(true);
        c.ease_slope(Vec3::new(0.0, 0.8, 0.6), 0.1);
        let eye = c.eye(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(c.leaned_eye(eye, Vec3::new(1.0, 2.0, 3.0), 0.0), eye);
    }

    #[test]
    fn at_the_eyes_the_keys_back_up_and_step_and_the_character_turns_with_the_view() {
        let s = camera(false);
        let mut k = MovementKeys::default();
        assert!(k.set_first_person(true, s).is_empty(), "nothing held");
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_FORWARD), s)),
            [(a::MOVE_FORWARD, true)]
        );
        assert_eq!(
            ids(&k.convert(Action::begin(a::MOVE_BACKWARD), s)),
            [(a::MOVE_BACKWARD, true)],
            "Back backs up rather than running toward the camera"
        );
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), s)),
            [(a::STRAFE_LEFT, true)]
        );
        assert_eq!(
            k.first_person_facing(s, 123.0, false),
            Some(123.0),
            "facing the view"
        );
        assert_eq!(
            k.first_person_facing(s, 123.0, true),
            None,
            "not against a carried turn"
        );
        let mut cast = k;
        assert!(cast.set_casting(true, s).is_empty());
        assert_eq!(
            cast.first_person_facing(s, 123.0, false),
            None,
            "the facing held for a spell"
        );
        // Back out with Forward still held: what the eyes asked for ends and the run takes over.
        let _ = k.convert(Action::end(a::MOVE_BACKWARD), s);
        let _ = k.convert(Action::end(a::TURN_LEFT), s);
        let out = ids(&k.set_first_person(false, s));
        assert!(out.contains(&(a::MOVE_FORWARD, false)), "{out:?}");
        assert_eq!(out.last(), Some(&(a::MOVE_FORWARD, true)), "{out:?}");
        assert_eq!(
            ids(&k.convert(Action::end(a::MOVE_FORWARD), s)),
            [(a::MOVE_FORWARD, false)]
        );
        // Under character-based movement the keys are the game's own either way, turning keys too.
        let ch = OrbitSettings {
            movement: MovementMode::Character,
            ..OrbitSettings::default()
        };
        let mut k = MovementKeys::default();
        assert!(k.set_first_person(true, ch).is_empty());
        assert_eq!(
            ids(&k.convert(Action::begin(a::TURN_LEFT), ch)),
            [(a::TURN_LEFT, true)]
        );
        assert_eq!(
            k.first_person_facing(ch, 10.0, false),
            None,
            "the turning key turns them"
        );
    }

    #[test]
    #[cfg_attr(not(feature = "retail-dats"), ignore = "reads retail data")]
    fn on_a_body_zoomed_past_the_closest_the_eye_is_the_games_in_head_spot_and_the_body_fades_out()
    {
        use pyreal_physics::math::V3 as _;
        let store = std::sync::Arc::new(pyreal_dat::testing::open_store().expect("retail dats"));
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region");
        let mut c = crate::character::Character::new(
            &store,
            &region,
            pyreal_world_data::landblock::DEFAULT_LANDBLOCK,
            (96.0, 96.0),
        )
        .expect("a body");
        let block = c.position().cell.landblock();
        let block = (i32::from(block.x()), i32::from(block.y()));
        let t = std::cell::Cell::new(10.0);
        // The frame loop's order: the body, the camera, then the parts posed.
        let tick = |c: &mut crate::character::Character, n: u32| {
            for _ in 0..n {
                t.set(t.get() + 1.0 / 30.0);
                c.update(pyreal_primitives::LocalTime(t.get()));
                c.update_camera(
                    crate::camera::CameraInput::default(),
                    pyreal_primitives::LocalTime(t.get()),
                    1.0 / 30.0,
                );
                let space = c.set_viewer_block(block);
                c.place_parts(space);
            }
        };
        c.camera.orbit_active = true;
        tick(&mut c, 3);
        let (eye, pivot) = eye_and_pivot(&c);
        let behind = eye.sub(pivot);
        for _ in 0..10 {
            c.camera.orbit.zoom(1.0);
        }
        tick(&mut c, 30);
        let feet = c.position().frame.origin;
        let (eye, _) = eye_and_pivot(&c);
        let rise = eye.z - feet.z;
        assert!(
            (rise - pyreal_world_data::eye::EYE_HEIGHT).abs() < 0.02,
            "at the game's eye height: {rise} m up"
        );
        let across = Vec3::new(eye.x - feet.x, eye.y - feet.y, 0.0).mag2().sqrt();
        assert!(
            (across - pyreal_world_data::eye::EYE_AHEAD).abs() < 0.03,
            "just ahead of the feet: {across} m"
        );
        assert!(near(c.camera.body_fade(), 1.0) && c.camera.from_the_eyes());
        assert!(
            near(c.camera.player_translucency, 0.0),
            "the body keeps its shadow"
        );
        // The game's first-person key brings it back out, to the closest distance.
        c.camera.on_action(
            crate::actions::camera::CameraCommand::SetInHead,
            c.object_id(),
            t.get(),
        );
        tick(&mut c, 30);
        let (eye, pivot) = eye_and_pivot(&c);
        let away = eye.sub(pivot).mag2().sqrt();
        assert!(
            (away - MIN_DISTANCE).abs() < 0.05,
            "back at the closest: {away} m"
        );
        assert!(near(c.camera.body_fade(), 0.0) && !c.camera.from_the_eyes());
        assert!(behind.mag2() > away * away, "it had come in from behind");
        // Reset View leaves the eyes for the starting distance.
        c.camera.orbit.zoom(1.0);
        tick(&mut c, 30);
        assert!(c.camera.from_the_eyes());
        c.camera.on_action(
            crate::actions::camera::CameraCommand::SetDefaultOffsets,
            c.object_id(),
            t.get(),
        );
        tick(&mut c, 60);
        assert!(!c.camera.orbit.first_person && near(c.camera.body_fade(), 0.0));
        let (eye, pivot) = eye_and_pivot(&c);
        let away = eye.sub(pivot).mag2().sqrt();
        assert!(away > MIN_DISTANCE + 1.0, "back out behind: {away} m");
    }
}
