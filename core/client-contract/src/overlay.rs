//! The overlay any UI draws over the world: textures it uploads under its own keys, and a list of
//! textured, tinted triangle batches and preview spaces, drawn in order after the world.
//!
//! A front end turns its own widgets into this list; the presentation draws it on whatever device
//! it has (or counts it, with none). Nothing here names a graphics API: a vertex is clip-space
//! position, a packed colour and a texture coordinate, and a batch says only which texture, how it
//! is sampled and how it is combined with what is already drawn.

use pyreal_primitives::Viewport;

/// Which family a texture key belongs to. Keys in different spaces never meet, whatever their
/// numbers, so a front end's image keys and its font keys cannot collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OverlaySpace {
    /// An image, shared with any other holder of the same key: a second upload under a key that is
    /// already resident is a cache hit, not a second texture.
    Image,
    /// A font's glyph sheet, shared the same way.
    Glyphs,
    /// A texture of this front end's own that is shared with nothing: the one white texel a flat
    /// fill samples. Uploading under a resident key replaces it.
    Local,
}

/// A texture, by the key its front end chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverlayTexture {
    pub space: OverlaySpace,
    pub key: u64,
}

/// What releasing a texture did, so a release can be counted rather than assumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayReleased {
    /// The texture's slot is free.
    Freed,
    /// Another holder of the same key still holds it.
    StillLinked,
    /// The device did not know the slot: a double release.
    Unknown,
    /// No texture was uploaded under that key.
    Absent,
}

/// One vertex: clip-space position (`-1..1`, `y` up), the colour as packed `0xAARRGGBB`, the
/// texture coordinate, and how far what is drawn is turned to grey (0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayVertex {
    pub position: [f32; 3],
    pub color: u32,
    pub uv: [f32; 2],
    pub grey: f32,
}

/// How a batch's texture is sampled: point or linear filtering, and whether each axis repeats
/// (wraps) or clamps at the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OverlaySampler {
    pub point: bool,
    pub wrap_u: bool,
    pub wrap_v: bool,
}

impl OverlaySampler {
    /// Point filtering, clamped on both axes: one texel to one pixel.
    pub const POINT_CLAMP: Self = Self {
        point: true,
        wrap_u: false,
        wrap_v: false,
    };
}

/// How a batch combines with what is already drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayMaterial {
    /// The texture times the vertex colour, alpha-blended over the frame.
    Image,
    /// Text: the colour is the vertex's alone and the texture gives only coverage, so one white
    /// glyph sheet draws text in every colour.
    Text,
    /// The frame's own colour inverted wherever the batch covers it (a selection highlight).
    Invert,
}

/// Whether a batch is hidden behind the world it is drawn over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OverlayDepth {
    /// Drawn over everything, whatever depth its vertices carry.
    #[default]
    Over,
    /// Hidden, pixel by pixel, wherever the world drawn this frame stands in front of it. Each
    /// vertex's `position[2]` is its depth as the world's own projection gives it: `z / w`, 0 at
    /// the near plane and 1 at the far. It writes no depth, so it hides nothing drawn after it. A
    /// presentation whose world leaves no such depth draws it over everything.
    World,
}

/// A creature-mode preview space: a small 3D scene with its own camera and light, drawn into a
/// rectangle of the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PreviewSpace {
    /// The portal-space swirl.
    Portal,
    /// The character-creation preview.
    CharGen,
    /// The paper doll.
    PaperDoll,
    /// The examination portrait.
    Examine,
    /// A tool's own, which no game screen draws: the world builder's look at one object.
    Tool,
}

/// How far a preview object's body reaches about its own upright axis, in metres: how low and
/// how high its parts go from where it stands, and how far out from the axis at each height,
/// whichever way it faces.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PreviewReach {
    pub low: f32,
    pub high: f32,
    /// The furthest any part reaches from the axis.
    pub out: f32,
    /// The furthest it reaches in each of [`Self::BANDS`] equal bands of its height, the lowest
    /// first: a head reaches less far than the arms under it, so it may stand nearer the view's
    /// top.
    pub bands: [f32; Self::BANDS],
}

impl PreviewReach {
    /// The height of the view a body is framed in, in radians, and how much of the view's
    /// half-height and half-width is left clear round it.
    pub const FOV: f32 = std::f32::consts::FRAC_PI_4;
    pub const ROOM: f32 = 0.1;
    /// How many bands of its height a body's reach is kept in.
    pub const BANDS: usize = 16;

    /// The reach of a body whose parts' corners are `points`: each as how far it is from the
    /// body's upright axis and how high above where the body stands. The body's own standing
    /// place is part of it.
    #[must_use]
    pub fn of(points: &[(f32, f32)]) -> Self {
        let mut reach = Self::default();
        for (out, up) in points {
            reach.low = reach.low.min(*up);
            reach.high = reach.high.max(*up);
            reach.out = reach.out.max(*out);
        }
        let tall = reach.high - reach.low;
        for (out, up) in points {
            #[allow(clippy::cast_precision_loss)] // sixteen bands
            let at = if tall > 0.0 {
                (up - reach.low) / tall * Self::BANDS as f32
            } else {
                0.0
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a band's number, from a share of the height that is never below nought.
            let band = (at.max(0.0) as usize).min(Self::BANDS - 1);
            reach.bands[band] = reach.bands[band].max(*out);
        }
        reach
    }

    /// Where a camera looking level along the space's +y stands to hold the whole body, however
    /// it is turned: `(back, up)`, the distance behind the body's axis and the height of the
    /// body's middle. The view is `fov` radians high and `aspect` times as wide, and `room` of
    /// its half-height and half-width (0 to 1) is left clear round the body.
    #[must_use]
    pub fn camera(self, fov: f32, aspect: f32, room: f32) -> (f32, f32) {
        use pyreal_primitives::num::math::{hypotf, tanf};
        let keep = (1.0 - room).clamp(0.1, 1.0);
        let up = tanf(fov / 2.0) * keep;
        let side = up * aspect.max(0.05);
        let tall = (self.high - self.low).max(0.02);
        let middle = (self.high + self.low) / 2.0;
        let out = self.out.max(0.01);
        // Each band of its height shows highest or lowest where it comes nearest the camera,
        // which is as far forward as that band reaches.
        #[allow(clippy::cast_precision_loss)] // sixteen bands
        let step = tall / Self::BANDS as f32;
        let mut back = 0.0_f32;
        for (n, reach) in self.bands.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let foot = self.low + step * n as f32;
            let from_middle = (foot - middle).abs().max((foot + step - middle).abs());
            back = back.max(reach + from_middle / up);
        }
        // Its sides show widest where the view's edge touches the round it turns in.
        let wide = out * hypotf(1.0, 1.0 / side);
        (back.max(wide).max(out + 0.05), middle)
    }
}

/// The one light a preview space is lit by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewLight {
    /// A point light.
    Point,
    /// A distant light from one direction, as the shipped spaces use.
    Directional,
    /// A spot light.
    Spot,
}

/// What a popped-out window shows this frame: a picture of its own, drawn on its own window over
/// black, from the same uploaded textures as the overlay.
#[derive(Debug, Clone)]
pub struct PopoutPicture {
    /// The window, as the host has it ([`crate::window::PopoutWindow`]).
    pub window: crate::window::PopoutWindow,
    /// The picture's triangles, in order, in clip space for a picture `window.size` big. Preview
    /// spaces, see-through grounds' blur and world depth are the game window's alone.
    pub items: Vec<OverlayItem>,
}

/// One step of the overlay, in drawing order.
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayItem {
    /// Triangles, three vertices each, over one texture.
    Triangles {
        material: OverlayMaterial,
        texture: OverlayTexture,
        sampler: OverlaySampler,
        depth: OverlayDepth,
        vertices: Vec<OverlayVertex>,
        /// The rectangle of the back buffer (in its pixels) outside which nothing of the batch is
        /// drawn; `None` draws it wherever its triangles fall.
        clip: Option<Viewport>,
    },
    /// A preview space, drawn into `rect` (in back-buffer pixels) at this point in the order.
    Preview { space: PreviewSpace, rect: Viewport },
    /// A see-through ground over `rect` (in back-buffer pixels): what is behind it, the world and
    /// what was drawn before it, is blurred `strength` (0..1) as strongly, where the player has UI
    /// Blur on. `surface` names the window, menu or tooltip it is the ground of: what that one drew
    /// before it is never blurred under it.
    Backdrop {
        rect: Viewport,
        strength: f32,
        surface: u32,
    },
}

/// A picture laid on the ground under a world object and drawn with the world: on the terrain
/// or the floor under it, hidden where something stands in front of it, and under the overlay.
/// A front end that wants one asks for it each frame; asking for none takes it away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundMarker {
    /// The object it lies under.
    pub object: pyreal_primitives::ObjectId,
    /// The picture, an overlay texture the front end has uploaded, and the part of it to lay
    /// down: `[left, top, right, bottom]` in texture coordinates.
    pub texture: OverlayTexture,
    pub uv: [f32; 4],
    /// The colour the picture is multiplied by, packed `0xAARRGGBB`.
    pub tint: u32,
    /// How wide it is, as a multiple of the radius the object is selected within.
    pub scale: f32,
    /// How far it is turned about the object, in radians.
    pub turn: f32,
}

/// A picture laid on the ground at a place and drawn with the world, as a [`GroundMarker`] is:
/// on the terrain there outdoors, following its shape, or level with the place on a floor indoors;
/// hidden where something stands in front of it, and under the overlay. A front end that wants
/// one asks for it each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundMark<P = pyreal_primitives::Position> {
    /// Where its centre lies.
    pub at: P,
    /// How far it reaches from its centre to each side, in metres.
    pub radius: f32,
    /// The picture, an overlay texture the front end has uploaded, and the part of it to lay
    /// down: `[left, top, right, bottom]` in texture coordinates; the picture's top points north
    /// before it is turned.
    pub texture: OverlayTexture,
    pub uv: [f32; 4],
    /// The colour the picture is multiplied by, packed `0xAARRGGBB`.
    pub tint: u32,
    /// How far it is turned about its centre, in radians, counter-clockwise seen from above, as a
    /// [`GroundMarker`] is turned: a picture turned by minus a heading's angle has its top toward
    /// that heading.
    pub turn: f32,
}

/// How a path drawn in the world looks (see [`PathStyle`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathLook {
    /// A faint glow that thins and fades along the path and shimmers a little.
    Glow,
    /// A flat band, soft at its edges.
    Ribbon,
    /// Short dashes along the path, moving along it.
    Dashes,
    /// A picture of the plugin's own, by its name in the plugin's pictures, repeated along the
    /// path with its width across it.
    Image(String),
}

/// How a path is drawn in the world: its look, and the measures it is drawn to.
#[derive(Debug, Clone, PartialEq)]
pub struct PathStyle {
    pub look: PathLook,
    /// How wide it is at its widest, metres.
    pub width: f32,
    /// How high over the ground or the floor it is held, metres; `None` for the middle of the
    /// character's body.
    pub height: Option<f32>,
    /// Its colour, `0xRRGGBB`.
    pub color: u32,
    /// How strongly it is drawn at its strongest, 0 to 1.
    pub glow: f32,
    /// How far along it has faded away, metres; 0 for no fading.
    pub fade: f32,
    /// How fast its pattern moves along it, metres a second (backward when less than 0).
    pub drift: f32,
    /// How far ahead along it is drawn, metres.
    pub reach: f32,
    /// Whether it starts at the character, what lies behind the character left out.
    pub from_player: bool,
}

/// One point of a [`WorldBand`]: the place it is over, and how it is drawn there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandPoint<P = pyreal_primitives::Position> {
    /// The place under it.
    pub at: P,
    /// How far over the ground or the floor under `at` it is held, metres.
    pub lift: f32,
    /// How far it reaches to each side of its line, metres.
    pub half_width: f32,
    /// The colour its picture is multiplied by there, packed `0xAARRGGBB`.
    pub tint: u32,
    /// How far along its picture it is there (the picture's `u`).
    pub u: f32,
}

/// A band drawn in the world through a line of points, turned about its line to face the camera:
/// held over the ground under each point as a [`GroundMark`] lies on it (on the terrain outdoors,
/// or its place's own height on a floor indoors), with its picture's `v` running from one edge
/// to the other and its `u` along it. Drawn with the world, hidden where something stands in
/// front of it, written into no depth. A front end that wants one asks for it each frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldBand<P = pyreal_primitives::Position> {
    pub points: Vec<BandPoint<P>>,
    /// The picture, an overlay texture the front end has uploaded.
    pub texture: OverlayTexture,
}

/// The waypoint's ring, laid on the ground round the player with an arrow on its rim pointing the
/// way to the waypoint: on the terrain or the floor, as the target ring is. With no player (explore
/// mode) it lies on the ground under the camera. A front end that wants it asks for it each frame;
/// asking for none takes it away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaypointRing {
    /// The way to the waypoint, in radians clockwise from north.
    pub bearing: f32,
    /// How wide the ring is, metres from its middle to its rim.
    pub radius: f32,
    /// How far over the ground the camera stands, metres, when there is no player to ring.
    pub camera_height: Option<f32>,
}

/// The waypoint's beacon: a pillar of light standing outdoors where the waypoint is, on the land's
/// height there or its water's, however far off. A front end that wants it asks for it each frame;
/// asking for none takes it away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaypointBeacon {
    /// Its landblock, as a cell id's top half (`0xXXYY0000`).
    pub cell: u32,
    /// Metres into the landblock, east and north.
    pub x: f32,
    pub y: f32,
    /// Two strands of light winding round each other, instead of a straight pillar.
    pub spiral: bool,
}

/// Where something this character has woken stands (an exploration marker it has found): an object
/// there that the art pack gives a dull and a glowing state is drawn glowing, and dull elsewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AwakePlace {
    pub cell: u32,
    /// Metres into its landblock.
    pub at: (f32, f32, f32),
    /// Woken just now, in this session: one that was drawn dull is seen to wake.
    pub fresh: bool,
}

/// What a navigation mark's route point does there: the picture inside its ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavGlyph {
    /// A point walked to.
    #[default]
    Point,
    /// A wait there.
    Pause,
    /// A portal used there.
    Portal,
    /// A recall cast there.
    Recall,
    /// A jump from there.
    Jump,
    /// Someone or something used there: a vendor, a person.
    Use,
    /// A line said in chat there.
    Chat,
}

/// A navigation mark: a ring laid on the ground at a route's point, as the selection's ring is,
/// in its own colour, with a picture inside for what the point does. A front end that wants them
/// asks for them each frame, in the route's order; asking for none takes them away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavMark {
    /// Where it lies.
    pub at: pyreal_primitives::Position,
    /// Metres from its middle to its rim.
    pub radius: f32,
    /// Its colour, packed `0xAARRGGBB`.
    pub colour: u32,
    pub glyph: NavGlyph,
    /// A jump's way, radians clockwise from north.
    pub heading: f32,
    /// The point walked to next: its ring turns, as the selection's does.
    pub next: bool,
    /// A trail runs on the ground to it from the mark before it.
    pub joined: bool,
    /// That trail lies on the land under it, however the land rises between its ends.
    pub draped: bool,
    /// How far along its line that trail starts, metres: its dashes run on from the trail before.
    pub along: f32,
    /// How thick its ring's lines and the trail to it are drawn, as a share of the usual.
    pub ring_weight: f32,
    pub trail_weight: f32,
}

/// The land's passability laid on the drawn ground round the character: each triangle of the
/// original land within the radius coloured by what a walking body makes of it, as the server
/// judges it (`pyreal_navigation::passability`), however smoothed the ground is drawn. Whoever
/// asks picks the colours; a colour of no alpha leaves that kind undrawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandShade {
    /// How far round the character, metres.
    pub radius: f32,
    /// The most triangles coloured, the nearest kept.
    pub most: usize,
    /// Walkable ground, packed `0xAARRGGBB`.
    pub floor: u32,
    /// Walkable ground under water the body wades.
    pub wade: u32,
    /// Ground too steep to stand on.
    pub steep: u32,
    /// A landblock of water, which stops a walking body.
    pub water: u32,
    /// How opaque the rim of steep ground or water is drawn in its own colour where it meets
    /// ground a body walks, 0 to 1; 0 draws no rim.
    pub outline: f32,
    /// Metres between the rim's dots along each edge; 0 draws it solid.
    pub dots: f32,
    /// A trap zone ([`LandTrap`]), drawn over the other kinds, indoors too, with the same rim.
    pub trap: u32,
    /// The trap zones to colour, the nearest first: whoever knows them fills them in.
    pub traps: [Option<LandTrap>; LAND_TRAPS],
    /// The hazard floors to colour as trap zones, the nearest first, likewise.
    pub floors: [Option<LandFloor>; LAND_FLOORS],
}

/// The most trap zones a [`LandShade`] colours.
pub const LAND_TRAPS: usize = 64;

/// The most hazard floors a [`LandShade`] colours.
pub const LAND_FLOORS: usize = 32;

/// A dungeon cell whose whole floor is a hazard (a lava or acid sheet), as the walks treat it: the
/// box round its floor, from its lowest south-west corner to its highest north-east one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandFloor {
    pub from: pyreal_primitives::Position,
    pub to: pyreal_primitives::Position,
}

/// A harmful spot the server places and never shows (a trap plate, hot or foul air), as
/// navigation keeps out of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandTrap {
    pub at: pyreal_primitives::Position,
    /// Metres level from `at` within which the body's middle sets it off.
    pub radius: f32,
}

/// Where an administrator's teleport aims: the drawn surface under the pointer (the ground, a
/// roof, a far hill), marked there with a ring and a pillar of light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeleAim {
    /// Its landblock, as a cell id's top half (`0xXXYY0000`).
    pub cell: u32,
    /// Metres into the landblock, east and north, and its height.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// How far from the camera it is, metres.
    pub distance: f32,
}

/// A picture of the world seen from straight above, for a radar: the ground, the water, the
/// buildings and the scenery about `at` (an outdoor place), with nothing that moves, at noon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AboveAsk {
    pub at: pyreal_primitives::Position,
    /// Metres across the square picture, west to east and south to north.
    pub across: f32,
    /// Its side in pixels.
    pub size: u32,
}

/// The picture an [`AboveAsk`] asked for, north up: `size` rows of `size` pixels, blue, green,
/// red and alpha each.
#[derive(Debug, Clone, PartialEq)]
pub struct AbovePicture {
    pub ask: AboveAsk,
    /// Counts the pictures drawn, so one drawn again for the same ask tells itself apart.
    pub drawn: u64,
    pub bgra: Vec<u8>,
}

#[cfg(test)]
mod reach_tests {
    use super::PreviewReach;

    /// The most of the view's half-height and half-width any of `points` takes, turned any way,
    /// seen from `back` behind the axis at `up`.
    fn taken(points: &[(f32, f32)], back: f32, up: f32, fov: f32, aspect: f32) -> (f32, f32) {
        use pyreal_primitives::num::math::tanf;
        let most = tanf(fov / 2.0);
        let (mut tall, mut wide) = (0.0_f32, 0.0_f32);
        for (out, high) in points {
            // Nearest the camera it shows highest; at the view's edge it shows widest.
            tall = tall.max((high - up).abs() / (back - out) / most);
            wide = wide.max(out / (back * back - out * out).sqrt() / (most * aspect));
        }
        (tall, wide)
    }

    #[test]
    fn the_camera_holds_tall_wide_and_huge_bodies_whole_with_room_round_them() {
        let fov = PreviewReach::FOV;
        // Each body by its corners: how far out, how high.
        let bodies: [&[(f32, f32)]; 5] = [
            // A person: feet, hands held out, shoulders, a head.
            &[(0.2, 0.0), (0.5, 0.9), (0.3, 1.5), (0.12, 1.8)],
            // Tall and thin, wide and low, long with a part under its feet, and very large.
            &[(0.6, 0.0), (0.4, 4.5)],
            &[(2.5, 0.0), (2.5, 0.8)],
            &[(3.5, -0.2), (1.0, 1.2)],
            &[(9.0, 0.0), (2.0, 14.0), (9.0, 7.0)],
        ];
        for points in bodies {
            let r = PreviewReach::of(points);
            for aspect in [0.5, 1.0, 1.8] {
                let (back, up) = r.camera(fov, aspect, 0.1);
                assert!((up - (r.high + r.low) / 2.0).abs() < 1e-5);
                let (tall, wide) = taken(points, back, up, fov, aspect);
                assert!(
                    tall <= 0.901 && wide <= 0.901,
                    "{r:?} {aspect}: {tall} {wide}"
                );
                // It is no smaller than it need be by more than a band's worth.
                assert!(tall.max(wide) > 0.75, "{r:?} {aspect}: {tall} {wide}");
            }
        }
    }

    #[test]
    fn a_head_that_reaches_less_far_than_the_arms_stands_nearer_the_top() {
        // The same height and the same arms, with a head as wide as the arms and a narrow one.
        let block = PreviewReach::of(&[(0.5, 0.0), (0.5, 1.8)]);
        let person = PreviewReach::of(&[(0.2, 0.0), (0.5, 0.9), (0.12, 1.8)]);
        let fov = PreviewReach::FOV;
        assert!(person.camera(fov, 2.0, 0.1).0 < block.camera(fov, 2.0, 0.1).0 - 0.2);
    }

    #[test]
    fn a_reach_holds_where_the_body_stands_though_no_part_is_there() {
        let r = PreviewReach::of(&[(0.3, 1.0), (0.3, 2.0)]);
        assert_eq!((r.low, r.high, r.out), (0.0, 2.0, 0.3));
        assert_eq!(PreviewReach::of(&[]), PreviewReach::default());
    }
}
