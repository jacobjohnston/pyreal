//! The map window: the world's picture, zoomed with the wheel or its buttons and panned by dragging.
//!
//! The picture draws three of its pixels to a landcell, 6123 to a side. It is drawn from the
//! landblocks of the data the client plays with ([`pyreal_scene::world_map`]): the world is read
//! and the picture of the whole at a third of that size ([`OVERVIEW`]) drawn in the background as
//! the player enters the world ([`MapView::preload`]), and kept until the data changes. Tiles of it
//! at its own size, or three times that in the closest views ([`TILE`], [`FINE`]), are drawn as a
//! view first needs them, one a frame, and let go when no view has needed them for a while or the
//! map closes.
//!
//! The picture names nothing: the places are drawn over it, the world's own when its server
//! publishes them ([`GameState::map_places`], a place store, [`drawn_places`]) and otherwise those
//! built in for the world's era ([`places_file`]). Players see the major towns, each a [`town_icon`] with its name, the
//! landmarks the era's own map drew, and the houses as the map is zoomed in far enough to tell
//! them apart; the other places join a player's map as they come across them
//! ([`crate::ui::discovery`]). An administrator sees every kind, and picks which with the Places
//! button.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use pyreal_client_contract::panels::map::{MapButton, MapClick};
use pyreal_navigation::{MarkKind, PlaceKind as KnownKind, PlaceStore};
use pyreal_primitives::num::math::hypotf;
use pyreal_primitives::Position;
use pyreal_scene::world_map::{Built, MapBuild, Pixels, WorldMap};

use super::Windows;
use crate::art::{AcArt as _, Art, Family, Image, Sprite};
use crate::draw::{Rect, WHITE};
use crate::ui::awareness as aw;
use crate::ui::dungeon::place_among;
use crate::ui::game::GameState;
use crate::ui::hud::glyphs;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};
use crate::ui::Outcome;

/// The picture's side, in its own pixels.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 6123.
pub const MAP_SIZE: f32 = pyreal_scene::world_map::SIDE as f32;
/// The open sea shown past each side of the picture, in its pixels: room for the names of the
/// places along the coasts.
const SEA: f32 = 600.0;
/// The side of the whole map, the picture and the sea round it, in the picture's pixels.
pub const WHOLE: f32 = MAP_SIZE + 2.0 * SEA;
/// The least zoom: the picture and all the sea round it. At 1 the picture alone fills the view.
pub const LEAST_ZOOM: f32 = MAP_SIZE / WHOLE;
/// The side of the picture of the whole.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 2048.
const OVERVIEW: f32 = pyreal_scene::world_map::OVERVIEW as f32;
/// How far past each edge of the picture its tiles are drawn, in its pixels.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 192.
const PAST: f32 = pyreal_scene::world_map::PAST as f32;
/// The same of the picture of the whole.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 65.
const OVERVIEW_PAST: f32 = pyreal_scene::world_map::OVERVIEW_PAST as f32 * MAP_SIZE / OVERVIEW;
/// What the picture of the whole is kept under.
pub const OVERVIEW_KEY: &str = "map.overview";
/// A tile's side, in its own pixels.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 512.
const TILE: f32 = pyreal_scene::world_map::TILE as f32;
/// How many times as large the picture's tiles are in the closest views.
#[allow(clippy::cast_possible_truncation)] // LINT-OK: 3.
const FINE: u32 = pyreal_scene::world_map::FINE as u32;
/// How far past its own size a picture is drawn before a larger one takes over.
const STRETCH: f32 = 1.3;
/// How long the picture stands still before it is drawn from copies made at its size, in seconds.
const STILL: f64 = 0.4;
/// How long a tile no view needs is kept, in seconds.
const TILE_KEPT: f64 = 30.0;

/// The picture's pixels to a unit of the game's coordinates: ten landcells of three pixels.
const PER_UNIT: f64 = 30.0;
/// Where 0E and 0N fall on the picture: landcell vertex `v` is drawn as the three pixels from `3v`,
/// and stands at `v / 10 - 101.95` on either axis.
const ORIGIN: (f64, f64) = (3060.0, 3063.0);
/// The west and south edge of the landscape, then its east and north edge.
const WORLD: (f64, f64) = (-101.95, 102.05);

/// How much a notch of the wheel zooms.
const WHEEL_STEP: f32 = 1.25;
/// How many screen pixels a picture pixel is drawn at, at the most.
const MOST_MAGNIFIED: f32 = 3.0;
/// The places built in for each era, by the era's name.
pub const PLACES_FILES: [&str; 3] = [
    "map-places-launch.tsv",
    "map-places-infiltration.tsv",
    "map-places-eor.tsv",
];
/// A town's icon, on the screen at this many layout units a side.
const TOWN_UNITS: f32 = 16.0;
/// The town icon's picture's side, in its pixels.
const TOWN_SIDE: u32 = 64;
/// The zoom from which portals' and dungeons' names are written beside their marks.
const PORTAL_NAMES_FROM: f32 = 4.0;
/// The zoom from which spawn areas' names are written beside their marks.
const SPAWN_NAMES_FROM: f32 = 2.0;
/// How near the pointer, in layout units, a mark answers it.
const MARK_REACH: f32 = 6.0;
/// A mark's side, in layout units.
const MARK_SIDE: f32 = 5.0;
/// How far, in layout units, the pointer may move between a press and its release for a click.
const CLICK_SLOP: f32 = 4.0;
/// Past this far from the screen's corner the pointer is nowhere: hidden, or gone from the window.
const NOWHERE: f32 = 1.0e5;
/// The map's button that opens the Interface options, where the markers are set.
pub const MARKERS: &str = "Markers";
const MARKERS_TIP: &str = "Opens the Interface options, where you set how the markers look.";
/// The magnifier's button, which shows the whole map: its name and what its tooltip says.
pub const RESET_ZOOM: &str = "Reset Zoom";
/// The zoom control's minus and plus boxes.
pub const ZOOM_OUT: &str = "Zoom Out";
pub const ZOOM_IN: &str = "Zoom In";
const RESET_ZOOM_TIP: &str = "Shows the whole map.";
/// The zoom control's track: its name and what its tooltip says.
const ZOOM: &str = "Zoom";
const ZOOM_TIP: &str = "Right-click to reset the zoom.";
/// The button that brings the map to the player: its name and what its tooltip says.
pub const HERE: &str = "Here";
const HERE_TIP: &str = "Centers the map on you.";
/// What a click on a link's arrow offers there.
pub const CREATE_WAYPOINT: &str = "Set Waypoint";
/// The right-click menu's choices: on a map item, then anywhere on the map.
pub use crate::ui::travel::{NAVIGATE, NAVIGATION};
pub const SHARE_LOCATION: &str = "Share Location";
pub const ADD_TO_JOURNAL: &str = "Add to Journal";
pub const FORGET_CORPSE: &str = "Forget Corpse";
pub const SET_WAYPOINT: &str = "Set Waypoint";
pub const CREATE_ROUTE: &str = "Create Route";
pub use super::map_teleport::TELEPORT_HERE;
/// Why Create Route is greyed: RynthSuite off, or a world without routes.
pub const ROUTE_NEEDS_RYNTHSUITE: &str =
    "Turn on Enable RynthSuite in the Interface options to make routes.";
pub const ROUTE_REFUSED: &str = "This server blocks RynthSuite routes.";
/// Create Route's question before it drops a route with unsaved changes, and its answers.
pub const DROP_THEM: &str = "Drop Them";
pub const CANCEL: &str = "Cancel";
/// A map item's tooltip line that names its menu.
pub(super) const MENU_TIP: &str = "Right-click for more choices.";

/// The least zoom the map shows a journal page's place or the player's own at.
const JOURNAL_ZOOM: f32 = 2.5;
/// A journal page's quill, its side in layout units, its orange and its dark edge.
const JOURNAL_MARK: f32 = 16.0;
pub const JOURNAL_COLOUR: u32 = 0xFFF0_8A24;
pub const JOURNAL_EDGE: u32 = 0xFF20_1408;
/// The waypoint's marker, on the screen at this many layout units a side.
const WAYPOINT_UNITS: f32 = 26.0;
/// The corpse's marker, on the screen at this many layout units a side.
const CORPSE_UNITS: f32 = 22.0;
/// What sets the waypoint to the corpse, here and under the radar.
pub const SET_WAYPOINT_TO_CORPSE: &str = "Set Waypoint to Corpse";

/// The player's arrow, the radar's tinted green, on the screen at this many layout units tall.
const YOU_UNITS: f32 = 24.0;
pub const YOU_TINT: u32 = 0xFF70_FF60;
/// The width of its white edge, in layout units.
const YOU_EDGE: f32 = 1.5;
/// The drawn arrow's picture's side, in its pixels.
const ARROW_SIDE: u32 = 64;
/// A link's arrow, on the screen at this many layout units a side, what it is kept under and its
/// fill: blue, green and red.
const PIN_UNITS: f32 = 26.0;
const PIN_KEY: &str = "map.pin";
const PIN_FILL: [f32; 3] = [240.0, 200.0, 60.0];
/// The player's arrow drawn when the radar's is missing, and its fill.
const YOU_KEY: &str = "map.you";
const YOU_FILL: [f32; 3] = [48.0, 192.0, 48.0];
/// The arrow's corners in its picture, from its tip, which points straight down at the middle of
/// the bottom edge but for a margin for its edge's filter.
const ARROW: [(f32, f32); 4] = [(32.0, 62.0), (10.0, 4.0), (32.0, 18.0), (54.0, 4.0)];

/// The pixel of the picture that `ns`, `ew` falls on.
#[must_use]
pub fn map_pixel(ns: f64, ew: f64) -> (f32, f32) {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: within the picture's few thousand.
    (
        (ORIGIN.0 + PER_UNIT * ew) as f32,
        (ORIGIN.1 - PER_UNIT * ns) as f32,
    )
}

/// The place `(ns, ew)` at pixel `(x, y)` of the picture; `None` off the landscape.
#[must_use]
pub fn map_place(x: f32, y: f32) -> Option<(f64, f64)> {
    let ew = (f64::from(x) - ORIGIN.0) / PER_UNIT;
    let ns = (ORIGIN.1 - f64::from(y)) / PER_UNIT;
    let on = |v: f64| (WORLD.0..WORLD.1).contains(&v);
    (on(ns) && on(ew)).then_some((ns, ew))
}

/// What a place on the map is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaceKind {
    /// A major town: the retail map draws its town's icon.
    Town,
    /// A smaller place the retail map marks with a cross, or a region it names.
    Landmark,
    Cottage,
    Villa,
    Mansion,
    Lifestone,
    /// A portal on the land into a dungeon.
    Dungeon,
    /// A portal on the land to elsewhere on the land.
    Portal,
    /// Where a portal on the land leads.
    Drop,
    MeetingHall,
    /// A portal into a block of apartments.
    Apartments,
    Vendor,
    /// Someone with something to say.
    Npc,
    /// Someone who takes items: where quests are turned in.
    Collector,
    Bindstone,
    /// Landblocks where the same region's creatures spawn.
    Spawn,
    /// Generators and creatures placed outdoors.
    Camp,
}

impl PlaceKind {
    /// Every kind.
    pub const ALL: [Self; 17] = [
        Self::Town,
        Self::Landmark,
        Self::Cottage,
        Self::Villa,
        Self::Mansion,
        Self::Lifestone,
        Self::Dungeon,
        Self::Portal,
        Self::Drop,
        Self::MeetingHall,
        Self::Apartments,
        Self::Vendor,
        Self::Npc,
        Self::Collector,
        Self::Bindstone,
        Self::Spawn,
        Self::Camp,
    ];

    /// The kind a places document names `name`; `None` for one this client does not know.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Its name in a places document.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Town => "town",
            Self::Landmark => "landmark",
            Self::Cottage => "cottage",
            Self::Villa => "villa",
            Self::Mansion => "mansion",
            Self::Lifestone => "lifestone",
            Self::Dungeon => "dungeon",
            Self::Portal => "portal",
            Self::Drop => "drop",
            Self::MeetingHall => "meeting_hall",
            Self::Apartments => "apartments",
            Self::Vendor => "vendor",
            Self::Npc => "npc",
            Self::Collector => "collector",
            Self::Bindstone => "bindstone",
            Self::Spawn => "spawn",
            Self::Camp => "camp",
        }
    }

    /// The zoom from which the map marks it.
    #[must_use]
    pub const fn marked_from(self) -> f32 {
        match self {
            Self::Town | Self::Landmark => LEAST_ZOOM,
            Self::Spawn => 1.5,
            Self::Portal | Self::Lifestone | Self::Dungeon => 2.0,
            Self::MeetingHall | Self::Apartments | Self::Bindstone => 3.0,
            Self::Mansion | Self::Drop | Self::Vendor | Self::Collector | Self::Camp => 4.0,
            Self::Villa | Self::Cottage | Self::Npc => 6.0,
        }
    }

    /// Whether a player sees every place of the kind; a player sees the others the era's map drew
    /// or they have found.
    #[must_use]
    pub const fn players_see(self) -> bool {
        matches!(
            self,
            Self::Town | Self::Cottage | Self::Villa | Self::Mansion
        )
    }

    /// Its mark's colour.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::Town | Self::Landmark => 0xFFF0_C860,
            Self::Portal => 0xFFB0_70E8,
            Self::Lifestone => 0xFF80_E8FF,
            Self::Cottage => 0xFF40_B050,
            Self::Villa => 0xFF40_70E0,
            Self::Mansion => 0xFFE0_4040,
            Self::Dungeon => 0xFFE0_8830,
            Self::Drop => 0xFFE8_E8E8,
            Self::MeetingHall => 0xFFF0_90C8,
            Self::Apartments => 0xFF50_B0B0,
            Self::Vendor => 0xFFFF_E040,
            Self::Npc => 0xFF90_D8A8,
            Self::Collector => 0xFFFF_A080,
            Self::Bindstone => 0xFF98_98FF,
            Self::Spawn => 0xFFC0_2870,
            Self::Camp => 0xFF90_4818,
        }
    }

    /// Whether its name is written beside its mark at `zoom`.
    #[must_use]
    pub fn named_at(self, zoom: f32) -> bool {
        match self {
            Self::Landmark => true,
            Self::Spawn => zoom >= SPAWN_NAMES_FROM,
            Self::Portal | Self::Dungeon => zoom >= PORTAL_NAMES_FROM,
            _ => false,
        }
    }
}

/// A place the map marks: what it is, its name, where it stands and a line more about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub kind: PlaceKind,
    pub name: String,
    pub ns: f64,
    pub ew: f64,
    /// Where a portal leads, what a dungeon holds, a spawn area's levels: a sentence a line.
    pub detail: Option<String>,
    /// The era's own in-game map drew it, so a player sees it from the start.
    pub on_era_map: bool,
    /// Where it stands, in its cell, at its height and facing, when its list says: a drop where
    /// its portal sends. `None` for a mark an older server wrote out of doors at height 0.
    pub at: Option<Position>,
    /// Where a portal's place sends, when its list says.
    pub to: Option<Position>,
}

/// `at` as a place's stored position: `None` for a spot out of doors at height 0, unturned, which
/// is how an older server wrote every mark.
#[must_use]
pub fn stored(at: &Position) -> Option<Position> {
    let flat = at.cell.0 & 0xFFFF < 0x100
        && at.frame.origin.z.abs() < 1e-4
        && at.frame.rotation == pyreal_primitives::Quat::IDENTITY;
    (!flat).then_some(*at)
}

impl PlaceKind {
    /// The kind a world's map mark is.
    #[must_use]
    pub const fn of_mark(kind: MarkKind) -> Self {
        match kind {
            MarkKind::Town => Self::Town,
            MarkKind::Landmark => Self::Landmark,
            MarkKind::Cottage => Self::Cottage,
            MarkKind::Villa => Self::Villa,
            MarkKind::Mansion => Self::Mansion,
            MarkKind::Lifestone => Self::Lifestone,
            MarkKind::Dungeon => Self::Dungeon,
            MarkKind::Portal => Self::Portal,
            MarkKind::Drop => Self::Drop,
            MarkKind::MeetingHall => Self::MeetingHall,
            MarkKind::Apartments => Self::Apartments,
            MarkKind::Vendor => Self::Vendor,
            MarkKind::Npc => Self::Npc,
            MarkKind::Collector => Self::Collector,
            MarkKind::Bindstone => Self::Bindstone,
            MarkKind::Spawn => Self::Spawn,
            MarkKind::Camp => Self::Camp,
        }
    }
}

/// The game's coordinates `(ns, ew)` of `at`: its landblock and its spot in it.
#[must_use]
pub fn spot(at: &Position) -> (f64, f64) {
    spot_in(at.cell.0, at.frame.origin.x, at.frame.origin.y)
}

/// The game's coordinates `(ns, ew)` of `x`, `y` metres into the landblock of `cell`.
#[must_use]
pub fn spot_in(cell: u32, x: f32, y: f32) -> (f64, f64) {
    let unit = |block: u32, m: f32| (f64::from(block) * 192.0 + f64::from(m)) / 240.0 - 101.95;
    let (bx, by) = (cell >> 24, (cell >> 16) & 0xFF);
    (unit(by, y), unit(bx, x))
}

/// The metres `(x, y)` into the landblock of `cell` that [`spot_in`] puts at `(ns, ew)`.
#[must_use]
pub fn local_in(cell: u32, ns: f64, ew: f64) -> (f32, f32) {
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres about a landblock.
    let metres = |block: u32, c: f64| ((c + 101.95) * 240.0 - f64::from(block) * 192.0) as f32;
    let (bx, by) = (cell >> 24, (cell >> 16) & 0xFF);
    (metres(bx, ew), metres(by, ns))
}

/// The game's position at map coordinates `(ns, ew)`, on the ground of its landcell: what
/// [`spot_in`] reads back. `None` off the map.
#[must_use]
pub fn position_at(ns: f64, ew: f64) -> Option<Position> {
    let (gx, gy) = ((ew + 101.95) * 240.0, (ns + 101.95) * 240.0);
    if !(0.0..192.0 * 255.0).contains(&gx) || !(0.0..192.0 * 255.0).contains(&gy) {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 254.
    let (bx, by) = ((gx / 192.0) as u32, (gy / 192.0) as u32);
    let (ox, oy) = (gx - f64::from(bx) * 192.0, gy - f64::from(by) * 192.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 7.
    let (cx, cy) = ((ox / 24.0) as u32, (oy / 24.0) as u32);
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: within a landblock.
    Some(Position::new(
        pyreal_primitives::CellId((bx << 24) | (by << 16) | (cx * 8 + cy + 1)),
        pyreal_primitives::Frame::new(
            pyreal_primitives::Vec3::new(ox as f32, oy as f32, 0.0),
            pyreal_primitives::Quat::IDENTITY,
        ),
    ))
}

/// The ground's height at `at`, an outdoor position, from the landscape of the data `art` holds.
pub(crate) fn ground_height(art: &Art, at: &Position) -> Option<f32> {
    let store = art.ac_data()?;
    let region = pyreal_world_data::landblock::load_region(&store).ok()?;
    let land = pyreal_world_data::land_source::DatLandSource::new(store, &region).ok()?;
    let block = pyreal_primitives::LandblockId(u16::try_from(at.cell.0 >> 16).ok()?);
    land.ground_height(block, at.frame.origin.x, at.frame.origin.y)
}

/// Whether interior cell `cell` of `store` is a dungeon's room, which can't see outside, rather
/// than a building's; `None` when the data has no such cell.
#[must_use]
pub fn cell_underground(store: &pyreal_dat::RetailDatStore, cell: u32) -> Option<bool> {
    use pyreal_assets::Decode as _;
    let id = pyreal_primitives::DataId(cell);
    let bytes = store.read_typed(pyreal_dat::DbType::Cell, id).ok()?;
    let cell = pyreal_assets::EnvCell::decode_payload_in(store.era_of(id), id, &bytes).ok()?;
    Some(cell.flags & 1 == 0)
}

/// The places built in for an era, from a place store of marks alone; none from text that is no
/// place store. Their towns and landmarks are those the era's own in-game map drew.
#[must_use]
pub fn read_places(bytes: &[u8]) -> Vec<Place> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|t| PlaceStore::from_text(t).ok())
        .map(|store| marks(&store, true, &|_| None))
        .unwrap_or_default()
}

/// A store's marks as places, less those `underground` says stand in a dungeon; `built_in` for
/// an era's own list, whose towns and landmarks are on its map.
fn marks(store: &PlaceStore, built_in: bool, underground: Underground<'_>) -> Vec<Place> {
    store
        .marks()
        .iter()
        .filter(|m| m.at.cell.0 & 0xFFFF < 0x100 || underground(m.at.cell.0) != Some(true))
        .map(|m| {
            let (ns, ew) = spot(&m.at);
            let kind = PlaceKind::of_mark(m.kind);
            Place {
                kind,
                name: m.name.clone(),
                ns,
                ew,
                detail: m.detail.clone(),
                on_era_map: built_in && matches!(kind, PlaceKind::Town | PlaceKind::Landmark),
                at: stored(&m.at),
                to: m.to,
            }
        })
        .collect()
}

/// The kinds a world's own places stand for when its server publishes no marks.
const SERVED_KINDS: [PlaceKind; 9] = [
    PlaceKind::Lifestone,
    PlaceKind::Dungeon,
    PlaceKind::Portal,
    PlaceKind::Drop,
    PlaceKind::MeetingHall,
    PlaceKind::Apartments,
    PlaceKind::Vendor,
    PlaceKind::Npc,
    PlaceKind::Collector,
];

/// How near, in the game's coordinates, a built-in place stands to a world's own for the two to
/// be the same: a few metres.
const SAME_SPOT: f64 = 0.02;

/// How near, in the game's coordinates, a world's town stands to a built-in one for the two to be
/// the same town: its drop point is off the town's middle, and towns stand further apart.
const SAME_TOWN: f64 = 2.0;

/// How near, in the game's coordinates, a world's landmark stands to a built-in one for the two to
/// be the same place.
const SAME_LANDMARK: f64 = 1.0;

/// `drawn` with the era's built-in towns and landmarks: a world's town where one stands takes its
/// name, and one the world has no town at is added; a world's landmark where a built-in one
/// stands gives way to it.
fn with_built_in_marks(mut drawn: Vec<Place>, built_in: &[Place]) -> Vec<Place> {
    for town in built_in.iter().filter(|p| p.kind == PlaceKind::Town) {
        let near = drawn
            .iter_mut()
            .filter(|p| p.kind == PlaceKind::Town)
            .map(|p| (hypot(p.ns - town.ns, p.ew - town.ew), p))
            .filter(|(d, _)| *d <= SAME_TOWN)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match near {
            Some((_, p)) => {
                p.name.clone_from(&town.name);
                p.on_era_map = true;
            }
            None => drawn.push(town.clone()),
        }
    }
    let landmarks: Vec<&Place> = built_in
        .iter()
        .filter(|p| p.kind == PlaceKind::Landmark)
        .collect();
    drawn.retain(|p| {
        p.kind != PlaceKind::Landmark
            || !landmarks
                .iter()
                .any(|l| hypot(p.ns - l.ns, p.ew - l.ew) <= SAME_LANDMARK)
    });
    drawn.extend(landmarks.into_iter().cloned());
    drawn
}

/// The places the map draws for a world whose server published `served` (a place store), over
/// `built_in`, those built in for its era:
///
/// - its marks, when it published them (version 2), with the era's built-in towns and landmarks: a
///   world's town where one stands takes its name, one the world has no town at is added, and a
///   world's landmark at a built-in one gives way to it;
/// - else its lifestones, vendors, people and portals in place of the built-in ones. What stands
///   in a dungeon is left out (a room in a landblock with nothing outdoors and nothing built in),
///   a portal into a dungeon in another landblock is that dungeon's entrance, and a portal across
///   the land marks where it leads. A built-in place of a kind they stand for at the same spot gives its kind
///   (a collector, a meeting hall) and its detail. The other kinds are the built-in ones;
/// - else, or for text that is no place store, the built-in places.
#[must_use]
pub fn drawn_places(served: Option<&str>, built_in: Vec<Place>) -> Vec<Place> {
    drawn_places_in(served, built_in, &|_| None)
}

/// Whether interior cell `cell` is a dungeon's room: `Some(true)` for one that can't see outside,
/// `Some(false)` for a building's, `None` with no record of it.
pub type Underground<'a> = &'a dyn Fn(u32) -> Option<bool>;

/// [`drawn_places`], with `underground` telling a dungeon's room from a building's. Without its
/// word a room in a landblock with nothing outdoors and nothing built in is a dungeon's.
#[must_use]
pub fn drawn_places_in(
    served: Option<&str>,
    built_in: Vec<Place>,
    underground: Underground<'_>,
) -> Vec<Place> {
    let Some(store) = served.and_then(|t| PlaceStore::from_text(t).ok()) else {
        return built_in;
    };
    if !store.marks().is_empty() {
        return with_built_in_marks(marks(&store, false, underground), &built_in);
    }
    if store.places().is_empty() {
        return built_in;
    }
    let outdoors = |at: &Position| at.cell.0 & 0xFFFF < 0x100;
    let block = |at: &Position| at.cell.0 >> 16;
    // A landblock with anything of the world's outdoors, or anything built in for its era, has
    // land; a room in one is a building's.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 255.
    let block_at = |v: f64| (((v + 101.95) * 240.0 / 192.0).floor().clamp(0.0, 255.0)) as u32;
    let land: std::collections::HashSet<u32> = store
        .places()
        .iter()
        .filter(|p| outdoors(&p.at))
        .map(|p| block(&p.at))
        .chain(
            built_in
                .iter()
                .map(|p| block_at(p.ew) << 8 | block_at(p.ns)),
        )
        .collect();
    // The built-in places a world's own stand for, by the square of the map they are in.
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: map coordinates are about ±100.
    let square = |(ns, ew): (f64, f64)| ((ns * 10.0).floor() as i32, (ew * 10.0).floor() as i32);
    let (stood_for, mut out): (Vec<Place>, Vec<Place>) = built_in
        .into_iter()
        .partition(|p| SERVED_KINDS.contains(&p.kind));
    let mut near: HashMap<(i32, i32), Vec<&Place>> = HashMap::new();
    for p in &stood_for {
        near.entry(square((p.ns, p.ew))).or_default().push(p);
    }
    let same = |(ns, ew): (f64, f64), kinds: &[PlaceKind]| {
        let (a, b) = square((ns, ew));
        (a - 1..=a + 1)
            .flat_map(|i| (b - 1..=b + 1).map(move |j| (i, j)))
            .filter_map(|k| near.get(&k))
            .flatten()
            .find(|p| kinds.contains(&p.kind) && hypot(p.ns - ns, p.ew - ew) <= SAME_SPOT)
            .copied()
    };
    let mut drops: Vec<Place> = Vec::new();
    for p in store.places() {
        if !outdoors(&p.at)
            && underground(p.at.cell.0).unwrap_or_else(|| !land.contains(&block(&p.at)))
        {
            continue;
        }
        let at = spot(&p.at);
        let (kind, kinds): (PlaceKind, &[PlaceKind]) = match p.kind {
            KnownKind::Lifestone => (PlaceKind::Lifestone, &[PlaceKind::Lifestone]),
            KnownKind::Vendor => (PlaceKind::Vendor, &[PlaceKind::Vendor]),
            KnownKind::Npc => (PlaceKind::Npc, &[PlaceKind::Npc, PlaceKind::Collector]),
            KnownKind::Portal => match &p.to {
                Some(to) if !outdoors(to) && block(to) != block(&p.at) => (
                    PlaceKind::Dungeon,
                    &[
                        PlaceKind::Dungeon,
                        PlaceKind::MeetingHall,
                        PlaceKind::Apartments,
                    ],
                ),
                _ => (
                    PlaceKind::Portal,
                    &[PlaceKind::Portal, PlaceKind::MeetingHall],
                ),
            },
            KnownKind::House => continue,
        };
        let known = same(at, kinds);
        let name = match (kind, known) {
            (PlaceKind::Dungeon, Some(k)) => k.name.clone(),
            (PlaceKind::Dungeon, None) => dungeon_name(&p.name).to_owned(),
            _ => p.name.clone(),
        };
        if kind == PlaceKind::Portal {
            if let Some(to) = p.to.as_ref().filter(|to| outdoors(to)) {
                let there = spot(to);
                let from = coords_text_f64(at);
                match drops
                    .iter_mut()
                    .find(|d| hypot(d.ns - there.0, d.ew - there.1) <= SAME_SPOT)
                {
                    Some(d) if !d.name.split(", ").any(|n| n == p.name) => {
                        d.name.push_str(", ");
                        d.name.push_str(&p.name);
                    }
                    Some(_) => {}
                    None => drops.push(Place {
                        kind: PlaceKind::Drop,
                        name: p.name.clone(),
                        ns: there.0,
                        ew: there.1,
                        detail: Some(format!("A portal at {from} leads here.")),
                        on_era_map: false,
                        at: Some(*to),
                        to: None,
                    }),
                }
            }
        }
        out.push(Place {
            kind: known.map_or(kind, |k| k.kind),
            name,
            ns: at.0,
            ew: at.1,
            detail: known.and_then(|k| k.detail.clone()),
            on_era_map: false,
            at: Some(p.at),
            to: p.to,
        });
    }
    out.extend(drops);
    out
}

/// A portal's name as its dungeon's: "Portal to Drudge Hideout" and "Drudge Hideout Portal" both
/// name "Drudge Hideout".
pub(super) fn dungeon_name(portal: &str) -> &str {
    portal
        .strip_prefix("Portal to ")
        .or_else(|| portal.strip_suffix(" Portal"))
        .unwrap_or(portal)
}

fn hypot(a: f64, b: f64) -> f64 {
    (a * a + b * b).sqrt()
}

#[allow(clippy::cast_possible_truncation)] // LINT-OK: a coordinate within the world.
pub(crate) fn coords_text_f64((ns, ew): (f64, f64)) -> String {
    coords_text(ns as f32, ew as f32)
}

/// The built-in places of `era`.
#[must_use]
pub const fn places_file(era: pyreal_primitives::EraId) -> &'static str {
    match era {
        pyreal_primitives::EraId::Launch => PLACES_FILES[0],
        pyreal_primitives::EraId::Infiltration => PLACES_FILES[1],
        pyreal_primitives::EraId::Eor => PLACES_FILES[2],
    }
}

/// `ns`, `ew` as the game writes a place: `42.2N 33.8E`.
fn coords_text(ns: f32, ew: f32) -> String {
    format!(
        "{:.1}{} {:.1}{}",
        ns.abs(),
        if ns >= 0.0 { "N" } else { "S" },
        ew.abs(),
        if ew >= 0.0 { "E" } else { "W" }
    )
}

/// A tile: how many times as large the picture is made, and its column and row there.
type Tile = (u32, i32, i32);

/// Where the map's picture comes from.
#[derive(Debug, Default)]
enum Picture {
    /// Not asked for yet, or let go.
    #[default]
    None,
    /// Being built from the data the art holds.
    Building(MapBuild),
    /// Built, or handed over ([`MapView::show`]).
    Ready(Arc<WorldMap>),
    /// The data held no world to draw: the plain ground until other data comes.
    Failed,
}

/// The world the map draws, kept from the first frame in the world until the data changes, and
/// over a log out and back in to the same data.
#[derive(Debug, Default)]
pub struct MapWorld {
    picture: Picture,
    /// The data it is drawn from; `None` for a picture handed over.
    data: Option<Weak<pyreal_dat::RetailDatStore>>,
    /// A picture of the whole built or handed over, given to the art when the map next draws.
    overview: Option<Pixels>,
}

/// The menu's rows: each choice, and why it is greyed.
type MenuRows = Vec<(&'static str, Option<&'static str>)>;

/// What a right click on the map was on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapItem {
    /// A place, or a link's arrow.
    Place,
    Waypoint,
    /// One of the player's corpses, by its marker's number.
    Corpse(u64),
    /// A journal page.
    Page,
    /// One of DreamWeave's pins, by its slot.
    Pin(u8),
}

/// The right-click menu: where it opened, the place it acts on and its name, and the item there;
/// for an administrator, Teleport Here's line or why it has none.
#[derive(Debug, Clone, PartialEq)]
pub struct MapMenu {
    pub at: (f32, f32),
    pub place: (f64, f64),
    pub name: Option<String>,
    pub item: Option<MapItem>,
    pub teleport: Option<Result<String, &'static str>>,
}

impl MapMenu {
    /// The place it acts on.
    pub(super) fn waypoint(&self) -> crate::ui::waypoint::Waypoint {
        crate::ui::waypoint::Waypoint {
            ns: self.place.0,
            ew: self.place.1,
            name: self.name.clone(),
        }
    }
}

/// What the places were read from: the world's era, and its own document by its address.
type PlacesFrom = (pyreal_primitives::EraId, Option<usize>, bool);

/// Which part of the picture the map window shows.
#[derive(Debug)]
pub struct MapView {
    /// How many times the fit: 1 shows the whole picture across the view's shorter side.
    pub zoom: f32,
    /// The size of the view on the screen, which sets the shape of the part shown.
    frame: (f32, f32),
    /// The picture's pixel in the middle of the view.
    pub centre: (f32, f32),
    /// Where the controls over the picture stand this frame.
    pub overlays: Vec<Rect>,
    /// The controls this frame, by name: the zoom slider and the buttons under the picture, which
    /// must never overlap.
    pub bar: Vec<(&'static str, Rect)>,
    /// Where the pointer last was in a pan under way.
    drag: Option<(f32, f32)>,
    /// Where the press that began it was.
    press: Option<(f32, f32)>,
    /// The place under the pointer this frame, `(ns, ew)`, and its name.
    pointed: Option<(f64, f64)>,
    pointed_name: Option<String>,
    /// The waypoint marker's tooltip, while the pointer is on it.
    pub(super) waypoint_tip: Option<(String, Vec<String>)>,
    /// Where the waypoint's marker was drawn this frame.
    pub waypoint_mark: Option<Rect>,
    /// Where DreamWeave's pins were drawn this frame, each by its slot.
    pub pin_marks: Vec<(u8, Rect)>,
    /// Where the player's arrow was drawn this frame.
    pub you_mark: Option<Rect>,
    /// Where the corpses' markers were drawn this frame, each by its number, the oldest first.
    pub corpse_marks: Vec<(u64, Rect)>,
    /// The arrow a coordinate link stood on the map: its place, and the name a waypoint there takes.
    pub pin: Option<((f64, f64), Option<String>)>,
    /// Where the link's arrow was drawn this frame.
    pub pin_mark: Option<Rect>,
    /// Where Create Waypoint is offered, and the name the waypoint takes.
    pub offer: Option<((f64, f64), Option<String>)>,
    /// Where Create Waypoint was drawn this frame.
    pub offer_button: Option<Rect>,
    /// The right-click menu open on the map.
    pub menu: Option<MapMenu>,
    /// Create Route waiting for a yes to drop the unsaved route: the place, and where it was asked.
    pub route_ask: Option<((f64, f64), (f32, f32))>,
    /// The question is Navigate's, to the place of this name.
    pub route_ask_navigate: Option<String>,
    /// The question's buttons this frame.
    pub route_ask_buttons: Vec<(&'static str, Rect)>,
    /// The menu's rows drawn this frame: each choice, where, and why it is greyed.
    pub menu_rows: Vec<(&'static str, Rect, Option<&'static str>)>,
    /// The journal page under the pointer this frame: its place and name.
    page_pointed: Option<((f64, f64), String)>,
    /// The tiles drawn, and when a view last needed each.
    tiles: HashMap<Tile, f64>,
    /// The part each view last showed, by where it stands, and when that last changed.
    shown_in: Vec<(Rect, Rect, f64)>,
    /// The places, once read, and what from: the era, and the world's own document by address.
    places: Option<(PlacesFrom, Arc<Vec<Place>>)>,
    /// The world the picture is drawn from.
    pub world: MapWorld,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            frame: (1.0, 1.0),
            centre: (MAP_SIZE / 2.0, MAP_SIZE / 2.0),
            overlays: Vec::new(),
            bar: Vec::new(),
            drag: None,
            press: None,
            pointed: None,
            pointed_name: None,
            waypoint_tip: None,
            waypoint_mark: None,
            pin_marks: Vec::new(),
            you_mark: None,
            corpse_marks: Vec::new(),
            pin: None,
            pin_mark: None,
            offer: None,
            offer_button: None,
            menu: None,
            route_ask: None,
            route_ask_navigate: None,
            route_ask_buttons: Vec::new(),
            menu_rows: Vec::new(),
            page_pointed: None,
            tiles: HashMap::new(),
            shown_in: Vec::new(),
            places: None,
            world: MapWorld::default(),
        }
    }
}

impl MapView {
    /// The world's places, as last read ([`super::Windows::world_places`]); none before.
    pub(crate) fn places_read(&self) -> &[Place] {
        self.places.as_ref().map_or(&[], |(_, p)| p.as_slice())
    }

    /// The part of the picture shown, in its pixels: shaped as the view, its shorter side
    /// `MAP_SIZE / zoom` across.
    #[must_use]
    pub fn shown(&self) -> Rect {
        let (w, h) = self.frame;
        let side = w.min(h).max(1.0);
        let span = MAP_SIZE / self.zoom;
        let (sw, sh) = (span * w / side, span * h / side);
        Rect::new(self.centre.0 - sw / 2.0, self.centre.1 - sh / 2.0, sw, sh)
    }

    /// The screen point of picture pixel `at`, the view drawn over `area`.
    #[must_use]
    pub fn on_screen(&self, area: Rect, at: (f32, f32)) -> (f32, f32) {
        let shown = self.shown();
        let k = area.w / shown.w;
        (area.x + (at.0 - shown.x) * k, area.y + (at.1 - shown.y) * k)
    }

    /// The picture pixel under screen point `at`, the view drawn over `area`.
    #[must_use]
    pub fn on_picture(&self, area: Rect, at: (f32, f32)) -> (f32, f32) {
        let shown = self.shown();
        let k = shown.w / area.w;
        (shown.x + (at.0 - area.x) * k, shown.y + (at.1 - area.y) * k)
    }

    /// Where the name of a mark at `x` on the screen begins, `w` wide and `gap` from the mark's
    /// middle: right of the mark, or left of it where the name would run past the view's edge and
    /// the view stands at the world's own.
    #[must_use]
    pub fn name_x(&self, area: Rect, x: f32, (gap, w): (f32, f32)) -> f32 {
        if self.at_edges().1 && x + gap + w > area.right() {
            x - gap - w
        } else {
            x + gap
        }
    }

    /// Where a town's name begins, `w` wide under the town at `x` on the screen: in the middle, or
    /// moved in from the view's edge where the view stands at the world's own.
    #[must_use]
    pub fn town_name_x(&self, area: Rect, x: f32, w: f32) -> f32 {
        let (west, east) = self.at_edges();
        let mut left = x - w / 2.0;
        if east {
            left = left.min(area.right() - w);
        }
        if west {
            left = left.max(area.x);
        }
        left
    }

    /// Whether the view reaches the world's west edge, and its east one.
    fn at_edges(&self) -> (bool, bool) {
        let shown = self.shown();
        (shown.x <= 0.5, shown.right() >= MAP_SIZE - 0.5)
    }

    /// The view shaped as `area` and held on the picture and the sea round it, at a zoom `area` can
    /// show; along a side that shows more than all of it, the picture stays in the middle.
    fn settle(&mut self, area: Rect) {
        self.frame = (area.w.max(1.0), area.h.max(1.0));
        self.zoom = self.zoom.clamp(LEAST_ZOOM, most_zoom(area));
        let shown = self.shown();
        let hold = |at: f32, span: f32| {
            let half = span / 2.0;
            if span >= WHOLE - 1.0 {
                MAP_SIZE / 2.0
            } else {
                at.clamp(half - SEA, MAP_SIZE + SEA - half)
            }
        };
        self.centre = (hold(self.centre.0, shown.w), hold(self.centre.1, shown.h));
    }

    /// The view the map opens with: the whole picture in the middle.
    const fn reset(&mut self) {
        self.zoom = 1.0;
        self.centre = (MAP_SIZE / 2.0, MAP_SIZE / 2.0);
    }

    /// Whether the map shows other than it opens with.
    fn moved(&self) -> bool {
        self.zoom != 1.0 || self.centre != (MAP_SIZE / 2.0, MAP_SIZE / 2.0)
    }

    /// Zoom to `zoom`, picture pixel `anchor` staying where it is on the screen.
    fn zoom_about(&mut self, area: Rect, zoom: f32, anchor: (f32, f32)) {
        let was = self.on_screen(area, anchor);
        self.zoom = zoom;
        self.settle(area);
        let now = self.on_screen(area, anchor);
        let k = self.shown().w / area.w;
        self.centre.0 += (now.0 - was.0) * k;
        self.centre.1 += (now.1 - was.1) * k;
        self.settle(area);
    }

    /// The tiles under the view of the picture made `times` as large, each with the part of the
    /// picture it draws.
    #[cfg(test)]
    fn tiles_shown(&self, times: u32) -> Vec<(Tile, Rect)> {
        Self::tiles_under(self.shown(), times)
    }

    /// The tiles under the part `shown` of the picture made `times` as large, each with the part of
    /// the picture it draws.
    fn tiles_under(shown: Rect, times: u32) -> Vec<(Tile, Rect)> {
        let side = tile_side(times);
        let drawn = past_edges(PAST);
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: held to what is drawn.
        let under = |from: f32, to: f32| {
            let at = |v: f32| (v.clamp(-PAST, MAP_SIZE + PAST - 0.5) / side).floor() as i32;
            at(from)..=at(to)
        };
        let mut tiles = Vec::new();
        for row in under(shown.y, shown.bottom()) {
            for col in under(shown.x, shown.right()) {
                #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen.
                let (x, y) = (col as f32 * side, row as f32 * side);
                let tile = Rect::new(x, y, side, side).intersect(&drawn);
                if let Some(part) = tile.and_then(|t| t.intersect(&shown)) {
                    tiles.push(((times, col, row), part));
                }
            }
        }
        tiles
    }

    /// Let go of the tiles no view has needed since `before`.
    fn let_tiles_go(&mut self, art: &Art, before: f64) {
        self.tiles.retain(|&tile, used| {
            let keep = *used >= before;
            if !keep {
                art.let_go(&tile_key(tile));
            }
            keep
        });
    }

    /// Draw from `built` rather than the data the art holds: a world drawn elsewhere.
    pub fn show(&mut self, built: Built) {
        self.world = MapWorld {
            picture: Picture::Ready(built.map),
            data: None,
            overview: built.overview,
        };
    }

    /// Whether the world the tiles are drawn from is here.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        matches!(self.world.picture, Picture::Ready(_))
    }

    /// The world the tiles are drawn from, once it is here.
    #[must_use]
    pub fn world_map(&self) -> Option<&Arc<WorldMap>> {
        match &self.world.picture {
            Picture::Ready(map) => Some(map),
            _ => None,
        }
    }

    /// Whether the world is being built.
    #[must_use]
    pub fn is_building(&self) -> bool {
        matches!(self.world.picture, Picture::Building(_))
    }

    /// The world kept up with the data `art` holds, a frame at a time and off the frame: built in
    /// the background once there is data, with the picture of the whole unless the art has it,
    /// taken once built, and built again for other data, the old pictures let go.
    pub fn preload(&mut self, art: &Art) {
        let store = art.ac_data();
        let given = self.world.data.is_none() && self.is_ready();
        let same = match (&self.world.data, &store) {
            (Some(was), Some(now)) => Weak::ptr_eq(was, &Arc::downgrade(now)),
            (was, now) => was.is_none() && now.is_none(),
        };
        if !given && !same {
            if self.world.data.is_some() {
                art.let_go(OVERVIEW_KEY);
                self.let_tiles_go(art, f64::INFINITY);
            }
            self.world = MapWorld {
                data: store.as_ref().map(Arc::downgrade),
                ..MapWorld::default()
            };
        }
        if let Picture::Building(build) = &mut self.world.picture {
            match build.poll() {
                Some(Ok(built)) => {
                    self.world.picture = Picture::Ready(built.map);
                    if built.overview.is_some() {
                        self.world.overview = built.overview;
                    }
                }
                Some(Err(e)) => {
                    tracing::warn!("the world map was not drawn: {e}");
                    self.world.picture = Picture::Failed;
                }
                None => {}
            }
        }
        let whole = self.world.overview.is_some() || art.lookup(OVERVIEW_KEY).is_some();
        let wanted = match self.world.picture {
            Picture::None => true,
            // Art drawn afresh over the same data has no picture of the whole.
            Picture::Ready(_) => !given && !whole,
            Picture::Building(_) | Picture::Failed => false,
        };
        if let Some(store) = store.filter(|_| wanted && !given) {
            self.world.picture = Picture::Building(MapBuild::in_background(store, !whole));
        }
    }

    /// The picture kept up with the data `art` holds ([`MapView::preload`]), and the picture of
    /// the whole given to the art once it is drawn.
    fn keep_picture(&mut self, art: &Art) {
        self.preload(art);
        if let Some(overview) = self.world.overview.take() {
            art.let_go(OVERVIEW_KEY);
            art.cached(OVERVIEW_KEY, || Some(image(overview)));
        }
    }

    /// Whether the view over `area` has shown `shown` for a moment, rather than being zoomed or
    /// moved: a copy made at each size on the way holds the frame up.
    fn still(&mut self, time: f64, area: Rect, shown: Rect) -> bool {
        /// The Map's view, the Navigation window's, and where each was before it was moved.
        const VIEWS: usize = 4;
        match self.shown_in.iter_mut().find(|v| v.0 == area) {
            Some(v) => {
                if v.1 != shown {
                    (v.1, v.2) = (shown, time);
                }
                time - v.2 >= STILL
            }
            None => {
                if self.shown_in.len() >= VIEWS {
                    self.shown_in.remove(0);
                }
                self.shown_in.push((area, shown, f64::NEG_INFINITY));
                true
            }
        }
    }

    /// The part `shown` of the picture, in its pixels, drawn over `area`: the picture of the
    /// whole, or its tiles where it is drawn larger than that has pixels for, over the sea. The
    /// Map draws its view through it, and the Navigation window its map.
    pub fn draw_part(&mut self, p: &mut Painter<'_>, time: f64, area: Rect, shown: Rect) {
        // Screen pixels to a pixel of the picture.
        let magnified = area.w / shown.w.max(1e-3);
        let close = magnified * MAP_SIZE > OVERVIEW * STRETCH;
        self.keep_picture(p.art);
        let overview = p.art.lookup(OVERVIEW_KEY).flatten();
        let still = self.still(time, area, shown);
        let draw = |p: &mut Painter<'_>, s: &Sprite, dst: Rect| {
            if still {
                p.sprite(s, dst, WHITE);
            } else {
                p.sprite_stretched(s, dst, WHITE);
            }
        };
        // One sea under it all and past the picture's edges: the picture is clear over the open sea.
        let [r, g, b] = pyreal_scene::world_map::sea_colour();
        p.fill(area, u32::from_be_bytes([0xFF, r, g, b]));
        let on_screen = |part: Rect| {
            let k = area.w / shown.w;
            Rect::new(
                area.x + (part.x - shown.x) * k,
                area.y + (part.y - shown.y) * k,
                part.w * k,
                part.h * k,
            )
        };
        let draw_overview = |p: &mut Painter<'_>| {
            let drawn = past_edges(OVERVIEW_PAST);
            if let (Some(whole), Some(part)) = (&overview, shown.intersect(&drawn)) {
                let k = whole.src.w / drawn.w;
                let (x, y) = (part.x - drawn.x, part.y - drawn.y);
                let src = Rect::new(x * k, y * k, part.w * k, part.h * k);
                draw(p, &Sprite { src, ..*whole }, on_screen(part));
            }
        };
        if !close {
            draw_overview(p);
            if overview.is_some() {
                picture_grid(p, area, shown, None);
            }
            self.let_tiles_go(p.art, time - TILE_KEPT);
            return;
        }
        let map = match &self.world.picture {
            Picture::Ready(map) => Some(Arc::clone(map)),
            _ => None,
        };
        let mut drawn = false;
        let mut parts = Vec::new();
        let mut waiting = false;
        let times = if magnified > STRETCH { FINE } else { 1 };
        for (at, part) in Self::tiles_under(shown, times) {
            let key = tile_key(at);
            let tile = p.art.lookup(&key).unwrap_or_else(|| {
                let map = map.as_ref().filter(|_| !drawn)?;
                drawn = true;
                let (_, col, row) = at;
                p.art
                    .cached(&key, || Some(image(map.tile(times as usize, (col, row)))))
            });
            match tile {
                Some(tile) => {
                    self.tiles.insert(at, time);
                    parts.push((tile, at, part));
                }
                None => waiting = true,
            }
        }
        if waiting {
            draw_overview(p);
        }
        let side = tile_side(times);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: 1 or 3.
        let fine = times as f32;
        for (tile, (_, col, row), part) in parts {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few dozen.
            let src = Rect::new(
                (part.x - col as f32 * side) * fine,
                (part.y - row as f32 * side) * fine,
                part.w * fine,
                part.h * fine,
            );
            draw(p, &Sprite { src, ..tile }, on_screen(part));
        }
        if overview.is_some() {
            picture_grid(p, area, shown, Some(times));
        }
        self.let_tiles_go(p.art, time - TILE_KEPT);
    }
}

/// The grid of five units over the picture and the ocean past its edges alike, where the part
/// `shown` of the picture is drawn over `area` from tiles made `times` as large, or from the
/// picture of the whole. A line is a pixel of what it is drawn over.
fn picture_grid(p: &mut Painter<'_>, area: Rect, shown: Rect, times: Option<u32>) {
    use pyreal_scene::world_map::{grid_colour, grid_lines, grid_strength};
    let k = area.w / shown.w;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: 1 or 3.
    let thick = k * times.map_or(MAP_SIZE / OVERVIEW, |t| 1.0 / t as f32);
    let strength = grid_strength(times.unwrap_or(1) as usize);
    let [r, g, b] = grid_colour();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 255.
    let colour = |alpha: u8| {
        let alpha = (f32::from(alpha) * strength).round() as u8;
        u32::from_be_bytes([alpha, r, g, b])
    };
    p.list.push_clip(area);
    for x in grid_lines(false, shown.x, shown.right()) {
        for (at, n, alpha) in line_pixels(area.x + (x - shown.x) * k - thick / 2.0, thick) {
            p.fill(Rect::new(at, area.y, n, area.h), colour(alpha));
        }
    }
    for y in grid_lines(true, shown.y, shown.bottom()) {
        for (at, n, alpha) in line_pixels(area.y + (y - shown.y) * k - thick / 2.0, thick) {
            p.fill(Rect::new(area.x, at, area.w, n), colour(alpha));
        }
    }
    p.list.pop_clip();
}

/// The whole pixels a line from `at`, `thick` across, stands on, as `(first, count, alpha)`: each
/// as strong as the line covers it, so it is as soft as the picture's own over the land.
fn line_pixels(at: f32, thick: f32) -> impl Iterator<Item = (f32, f32, u8)> {
    let (from, to) = (at, at + thick);
    let (first, last) = (from.floor(), (to - 1e-3).floor());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 255.
    let alpha = move |x: f32| {
        let cover = (to.min(x + 1.0) - from.max(x)).clamp(0.0, 1.0);
        (cover * 255.0).round() as u8
    };
    let ends = if last > first {
        [
            (first, 1.0, alpha(first)),
            (first + 1.0, last - first - 1.0, 255),
            (last, 1.0, alpha(last)),
        ]
    } else {
        [(first, 1.0, alpha(first)), (0.0, 0.0, 0), (0.0, 0.0, 0)]
    };
    ends.into_iter().filter(|(_, n, a)| *n > 0.0 && *a > 0)
}

/// `pixels` as the art keeps a picture.
fn image(pixels: Pixels) -> Image {
    Image {
        width: pixels.width,
        height: pixels.height,
        bgra: pixels.bgra,
    }
}

/// The arrow's picture: red, in a white edge that shows on every ground the map has.
fn arrow_image(fill: [f32; 3]) -> Image {
    let side = ARROW_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    // Distance from `(x, y)` to the arrow's edge, negative inside.
    let distance = |x: f32, y: f32| {
        let mut nearest = f32::MAX;
        let mut inside = false;
        for (i, &(ax, ay)) in ARROW.iter().enumerate() {
            let (bx, by) = ARROW[(i + 1) % ARROW.len()];
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let (ox, oy) = (x - ax - t * dx, y - ay - t * dy);
            nearest = nearest.min(ox * ox + oy * oy);
            if (ay > y) != (by > y) && x < ax + (y - ay) / dy * dx {
                inside = !inside;
            }
        }
        let d = nearest.sqrt();
        if inside {
            -d
        } else {
            d
        }
    };
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let d = distance((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let red = ((-d - 4.0) + 0.5).clamp(0.0, 1.0);
        let cover = (0.5 - d).clamp(0.0, 1.0);
        let blend = |white: f32, fill: f32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a colour channel, clamped to its range above.
            {
                (white * (1.0 - red) + fill * red) as u8
            }
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: a coverage in 0..1 scaled to a byte.
        px.copy_from_slice(&[
            blend(255.0, fill[0]),
            blend(255.0, fill[1]),
            blend(255.0, fill[2]),
            (cover * 255.0) as u8,
        ]);
    }
    Image {
        width: ARROW_SIDE,
        height: ARROW_SIDE,
        bgra,
    }
}

/// The radar's arrow, the part `src` of `atlas`, tinted [`YOU_TINT`] over a white edge
/// [`YOU_EDGE`] layout units wide, with a margin for the edge.
fn you_image(atlas: &Image, src: Rect) -> Option<Image> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x0, y0, w, h) = (src.x as u32, src.y as u32, src.w as u32, src.h as u32);
    // The edge in the piece's own pixels, as wide on the screen at every size of the piece.
    #[allow(clippy::cast_precision_loss)]
    let edge = YOU_EDGE * h as f32 / YOU_UNITS;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let m = edge.ceil() as u32 + 1;
    let (ow, oh) = (w + 2 * m, h + 2 * m);
    let alpha = |x: i64, y: i64| -> f32 {
        if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
            return 0.0;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let a = atlas.pixel(x0 + x as u32, y0 + y as u32)[3];
        f32::from(a) / 255.0
    };
    let tint = YOU_TINT.to_be_bytes();
    let reach = i64::from(m);
    let mut bgra = Vec::with_capacity((ow * oh * 4) as usize);
    for oy in 0..i64::from(oh) {
        for ox in 0..i64::from(ow) {
            let (sx, sy) = (ox - reach, oy - reach);
            // The white edge: the arrow grown by `edge`, softened over its last pixel.
            let mut white: f32 = 0.0;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    #[allow(clippy::cast_precision_loss)]
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    let soft = (edge + 0.5 - d).clamp(0.0, 1.0);
                    if soft > 0.0 {
                        // A thin, soft tip grows a whole edge too.
                        let a = (alpha(sx + dx, sy + dy) * 2.0).min(1.0);
                        white = white.max(a * soft);
                    }
                }
            }
            let [b, g, r, a] = if sx >= 0 && sy >= 0 && sx < i64::from(w) && sy < i64::from(h) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                atlas.pixel(x0 + sx as u32, y0 + sy as u32)
            } else {
                [0; 4]
            };
            let fa = f32::from(a) / 255.0;
            let out_a = fa + white * (1.0 - fa);
            let mix = |c: u8, t: u8| {
                let tinted = f32::from(c) * f32::from(t) / 255.0;
                let v = (tinted * fa + 255.0 * white * (1.0 - fa)) / out_a.max(1e-6);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // LINT-OK: a colour channel within 0..255.
                {
                    v.clamp(0.0, 255.0) as u8
                }
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            // LINT-OK: a coverage in 0..1 scaled to a byte.
            bgra.extend_from_slice(&[
                mix(b, tint[3]),
                mix(g, tint[2]),
                mix(r, tint[1]),
                (out_a * 255.0).round() as u8,
            ]);
        }
    }
    Some(Image {
        width: ow,
        height: oh,
        bgra,
    })
}

/// Which of the retail map's town glyphs a town wears: its heritage's, or a settlement's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TownStyle {
    /// A house under a pointed roof.
    Aluvian,
    /// A dome over an arched door.
    Gharundim,
    /// A pagoda under a wide eave.
    Sho,
    /// A small house, drawn smaller.
    Settlement,
}

/// The towns the retail map draws with a heritage's glyph; any other town is a settlement.
const TOWN_STYLES: [(&str, TownStyle); 33] = [
    ("Arwic", TownStyle::Aluvian),
    ("Cragstone", TownStyle::Aluvian),
    ("Dryreach", TownStyle::Aluvian),
    ("Eastham", TownStyle::Aluvian),
    ("Fort Tethana", TownStyle::Aluvian),
    ("Glenden Wood", TownStyle::Aluvian),
    ("Holtburg", TownStyle::Aluvian),
    ("Lytelthorpe", TownStyle::Aluvian),
    ("Rithwic", TownStyle::Aluvian),
    ("Al-Arqas", TownStyle::Gharundim),
    ("Al-Jalima", TownStyle::Gharundim),
    ("Ayan Baqur", TownStyle::Gharundim),
    ("Khayyaban", TownStyle::Gharundim),
    ("Qalaba'r", TownStyle::Gharundim),
    ("Samsur", TownStyle::Gharundim),
    ("Tufa", TownStyle::Gharundim),
    ("Uziz", TownStyle::Gharundim),
    ("Xarabydun", TownStyle::Gharundim),
    ("Yaraq", TownStyle::Gharundim),
    ("Zaikhal", TownStyle::Gharundim),
    ("Baishi", TownStyle::Sho),
    ("Hebian-to", TownStyle::Sho),
    ("Kara", TownStyle::Sho),
    ("Kryst", TownStyle::Sho),
    ("Lin", TownStyle::Sho),
    ("MacNiall's Freehold", TownStyle::Sho),
    ("Mayoi", TownStyle::Sho),
    ("Nanto", TownStyle::Sho),
    ("Sawato", TownStyle::Sho),
    ("Shoushi", TownStyle::Sho),
    ("Tou-Tou", TownStyle::Sho),
    ("Wai Jhou", TownStyle::Sho),
    ("Yanshi", TownStyle::Sho),
];

impl TownStyle {
    pub const ALL: [Self; 4] = [Self::Aluvian, Self::Gharundim, Self::Sho, Self::Settlement];

    /// The glyph of the town named `name`.
    #[must_use]
    pub fn of(name: &str) -> Self {
        TOWN_STYLES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
            .map_or(Self::Settlement, |&(_, style)| style)
    }

    /// Its icon's key in the art.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Aluvian => "map.town.aluvian",
            Self::Gharundim => "map.town.gharundim",
            Self::Sho => "map.town.sho",
            Self::Settlement => "map.town.settlement",
        }
    }

    /// Its icon's side, as a share of a town's.
    #[must_use]
    pub const fn size(self) -> f32 {
        match self {
            Self::Settlement => 0.75,
            _ => 1.0,
        }
    }

    /// Signed distances to the glyph's solid and to its doorway at `(u, v)`, in the retail map's
    /// pixels, its outline traced from that map's icons.
    fn glyph(self, u: f32, v: f32) -> (f32, f32) {
        let boxed = |(x0, y0, x1, y1): (f32, f32, f32, f32)| {
            let dx = (x0 - u).max(u - x1);
            let dy = (y0 - v).max(v - y1);
            hypotf(dx.max(0.0), dy.max(0.0)) + dx.max(dy).min(0.0)
        };
        let round = |(cx, cy): (f32, f32), r: f32| hypotf(u - cx, v - cy) - r;
        match self {
            Self::Aluvian => {
                let roof = polygon(
                    (u, v),
                    &[
                        (2.5, -0.35),
                        (5.35, 2.5),
                        (5.35, 3.05),
                        (-0.35, 3.05),
                        (-0.35, 2.5),
                    ],
                );
                let walls = boxed((1.0, 2.9, 4.0, 5.0));
                (roof.min(walls), boxed((2.0, 3.0, 3.0, 5.1)))
            }
            Self::Gharundim => {
                let dome = boxed((0.0, 1.2, 5.0, 4.0))
                    .min(boxed((1.2, 0.0, 3.8, 1.3)))
                    .min(round((1.2, 1.2), 1.2))
                    .min(round((3.8, 1.2), 1.2));
                let door = boxed((2.0, 2.5, 3.0, 4.1)).min(round((2.5, 2.5), 0.5));
                (dome, door)
            }
            Self::Sho => {
                let eave = polygon(
                    (u, v),
                    &[(-0.35, -0.1), (5.35, -0.1), (4.55, 1.05), (0.45, 1.05)],
                );
                let body = boxed((1.0, 0.9, 4.0, 4.0));
                (eave.min(body), boxed((2.0, 2.0, 3.0, 4.1)))
            }
            Self::Settlement => {
                let house = boxed((0.0, 1.0, 3.0, 3.0)).min(boxed((1.0, 0.0, 2.0, 1.05)));
                (house, f32::MAX)
            }
        }
    }

    /// The glyph's middle in the retail map's pixels, and how many of the icon's pixels one is.
    const fn frame(self) -> ((f32, f32), f32) {
        match self {
            Self::Aluvian => ((2.5, 2.33), 6.4),
            Self::Gharundim => ((2.5, 2.0), 6.4),
            Self::Sho => ((2.5, 1.95), 6.4),
            Self::Settlement => ((1.5, 1.5), 9.0),
        }
    }
}

/// Signed distance from `p` to the polygon `v`, negative inside.
fn polygon(p: (f32, f32), v: &[(f32, f32)]) -> f32 {
    let dot = |a: (f32, f32), b: (f32, f32)| a.0 * b.0 + a.1 * b.1;
    let sub = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0, a.1 - b.1);
    let mut d = dot(sub(p, v[0]), sub(p, v[0]));
    let mut sign = 1.0;
    for i in 0..v.len() {
        let (vi, vj) = (v[i], v[(i + v.len() - 1) % v.len()]);
        let e = sub(vj, vi);
        let w = sub(p, vi);
        let t = (dot(w, e) / dot(e, e)).clamp(0.0, 1.0);
        let b = (w.0 - e.0 * t, w.1 - e.1 * t);
        d = d.min(dot(b, b));
        let c = (p.1 >= vi.1, p.1 < vj.1, e.0 * w.1 > e.1 * w.0);
        if (c.0 && c.1 && c.2) || (!c.0 && !c.1 && !c.2) {
            sign = -sign;
        }
    }
    sign * d.sqrt()
}

/// A town's icon: its glyph ([`TownStyle`]) on a gold disc in a dark rim, drawn at [`TOWN_SIDE`]
/// a side.
#[must_use]
pub fn town_icon(style: TownStyle) -> Image {
    let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let (rim, gold, stone) = ([40.0, 28.0, 16.0], [236.0, 196.0, 96.0], [58.0, 40.0, 22.0]);
    let ((cu, cv), unit) = style.frame();
    let side = TOWN_SIDE as usize;
    let mut bgra = vec![0; side * side * 4];
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: within the picture's few pixels.
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let centre = hypotf(x - 32.0, y - 32.0);
        let mut colour = mix(rim, gold, cover(centre - 26.5));
        let (solid, opening) = style.glyph((x - 32.0) / unit + cu, (y - 32.5) / unit + cv);
        colour = mix(colour, stone, cover(solid * unit));
        colour = mix(colour, gold, cover(opening * unit));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // LINT-OK: colour channels and a coverage, each clamped to its range.
        px.copy_from_slice(&[
            colour[2] as u8,
            colour[1] as u8,
            colour[0] as u8,
            (cover(centre - 30.0) * 255.0) as u8,
        ]);
    }
    Image {
        width: TOWN_SIDE,
        height: TOWN_SIDE,
        bgra,
    }
}

/// The most `area` zooms the picture.
fn most_zoom(area: Rect) -> f32 {
    (MOST_MAGNIFIED * MAP_SIZE / area.w.min(area.h).max(1.0)).max(1.0)
}

/// `text` written as a link from `(x, y)`: underlined in its own colour. Where it was drawn, and
/// whether it was clicked.
pub(super) fn link_text(
    p: &mut Painter<'_>,
    ctx: &mut Ctx<'_>,
    style: &TextStyle,
    (x, y): (f32, f32),
    text: &str,
) -> (Rect, bool) {
    let k = p.scale;
    let r = Rect::new(x, y, p.measure(style, text), p.line_height(style));
    let over = ctx.over(&r);
    p.text(style, x, y, text);
    p.fill(
        Rect::new(x, r.bottom() - 2.0 * k, r.w, k.max(1.0)),
        style.colour,
    );
    (r, over && ctx.input.clicked(&r))
}

/// What tile `(col, row)` of the picture made `times` as large is kept under.
#[must_use]
pub fn tile_key((times, col, row): Tile) -> String {
    format!("map.tile-{times}-{col}-{row}")
}

/// The picture and `past` of its pixels more on each side.
fn past_edges(past: f32) -> Rect {
    let side = MAP_SIZE + 2.0 * past;
    Rect::new(-past, -past, side, side)
}

/// A tile's side in the picture's own pixels, of the picture made `times` as large.
#[allow(clippy::cast_precision_loss)] // LINT-OK: 1 or 3.
fn tile_side(times: u32) -> f32 {
    TILE / times as f32
}

/// What stands over the map keeps this far in from its sides and from its top and foot, clear of
/// the coordinates written along its edges, in points.
pub(super) const OVER_X: f32 = 38.0;
pub(super) const OVER_Y: f32 = 26.0;
/// A control's height, the room between two, the magnifier's side on its button, and the most
/// the zoom control runs across, in points.
const CONTROL_H: f32 = 26.0;
const CONTROL_GAP: f32 = 6.0;
const LENS: f32 = 16.0;
const ZOOM_W: f32 = 260.0;
/// The Dungeon tab's zoom control's least and most width, in points.
const DUNGEON_ZOOM_W: (f32, f32) = (110.0, 160.0);
/// How much a press of the zoom control's minus or plus zooms.
const BUTTON_STEP: f32 = 1.5;
/// The panel of controls under the map: its height and the room at its ends, in points.
const PANEL_H: f32 = 38.0;
const PANEL_PAD: f32 = 8.0;
/// The room inside a backing at either end of its text, in points.
const CHIP_PAD: f32 = 8.0;
/// A backing's fill and its rim.
const CHIP_FILL: u32 = 0xC014_120C;
const CHIP_RIM: u32 = 0x99C8_9B4E;
/// The panel's top rule.
const PANEL_RULE: u32 = 0xFF4A_3E28;
/// The grid: its lines, the band along the edges its coordinates are written in, in points, the
/// coordinates' colour, and the closest its lines come in points.
const GRID_LINE: u32 = 0x38FF_FFFF;
const GRID_BAND: f32 = 20.0;
const GRID_TEXT: u32 = 0xFFF3_EAD2;
const GRID_MIN: f32 = 64.0;
/// The steps the grid's lines may stand apart, in the game's coordinates.
const GRID_STEPS: [f64; 7] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

/// Where the controls stand this frame, in the panel under the map.
#[derive(Debug, Clone, Copy)]
pub(super) struct MapLayout {
    lens: Rect,
    here: Rect,
    zoom: Rect,
    markers: Rect,
    teleport: Option<Rect>,
}

impl MapLayout {
    /// Every control's place.
    fn all(&self) -> Vec<Rect> {
        [self.lens, self.here, self.zoom, self.markers]
            .into_iter()
            .chain(self.teleport)
            .collect()
    }
}

/// The panel under the map in `body`, and the map over it.
fn map_split(body: Rect, k: f32) -> (Rect, Rect) {
    let h = (PANEL_H * k).round();
    let area = Rect::new(
        body.x.round(),
        body.y.round(),
        body.w.floor(),
        (body.h - h).floor(),
    );
    (area, Rect::new(area.x, area.bottom(), area.w, h))
}

/// Where the controls stand in `panel` under the map: the magnifier's button, Here and the zoom
/// control at the left, and an administrator's Teleport portal, then Markers, at the right.
fn map_layout(p: &Painter<'_>, state: &GameState, panel: Rect) -> MapLayout {
    let k = p.scale;
    let (h, gap) = (CONTROL_H * k, CONTROL_GAP * k);
    let y = panel.y + (panel.h - h) / 2.0;
    let mw = kit::button_label_width(p, MARKERS) + 24.0 * k;
    let markers = Rect::new(panel.right() - PANEL_PAD * k - mw, y, mw, h);
    let teleport = state
        .is_admin
        .then(|| Rect::new(markers.x - gap - h, y, h, h));
    let lens = Rect::new(panel.x + PANEL_PAD * k, y, h, h);
    let here = Rect::new(lens.right() + gap, y, h, h);
    // The zoom control takes the room the buttons leave, up to its most.
    let end = teleport.map_or(markers.x, |t| t.x) - 3.0 * gap;
    let x = here.right() + gap;
    let zoom = Rect::new(x, y, (end - x).clamp(0.0, ZOOM_W * k), h);
    MapLayout {
        lens,
        here,
        zoom,
        markers,
        teleport,
    }
}

/// The Dungeon tab's box that lights every level.
const ALL_LEVELS: &str = "Show All Levels";
/// The Dungeon tab's level buttons' least and most width, in points.
const LEVEL_W: (f32, f32) = (32.0, 64.0);

/// Where the Dungeon tab's controls stand: in the two rows under the map, but for the level's
/// number and the zoom control, which stand over the map's corners where a row has no room.
struct DungeonBar {
    up: Rect,
    down: Rect,
    level: Rect,
    level_over_map: bool,
    here: Rect,
    all_levels: Rect,
    zoom: Rect,
    zoom_over_map: bool,
    /// What shows: each box's caption, its tooltip and where it is.
    switches: Vec<(&'static str, &'static str, Rect)>,
    markers: Rect,
}

impl DungeonBar {
    /// The controls that stand over the map.
    fn over_map(&self) -> impl Iterator<Item = Rect> {
        let level = self.level_over_map.then_some(self.level);
        level
            .into_iter()
            .chain(self.zoom_over_map.then_some(self.zoom))
    }
}

/// The level shown of `n`, counted from the top.
fn level_words(n: usize, level: usize) -> String {
    format!("Level {} of {n}", n - level)
}

/// The Dungeon tab's controls under the map `area`, on level `level` of `n`.
fn dungeon_bar(
    p: &Painter<'_>,
    area: Rect,
    (n, level): (usize, usize),
    rynthsuite: bool,
) -> DungeonBar {
    let k = p.scale;
    let small = TextStyle::new(Family::Body, 12.0, WHITE);
    let (h, over) = (CONTROL_H * k, 8.0 * k);
    let row = area.bottom() + 10.0 * k;
    // The first row: the levels at the left, Here and Show All Levels at the right.
    let text = TextStyle::new(Family::Body, 14.0, WHITE);
    let words = p.measure(&text, &level_words(n, level));
    let mut all_w = p.measure(&small, ALL_LEVELS) + 28.0 * k;
    let level_over_map = area.w < 146.0 * k + words + 12.0 * k + 88.0 * k + all_w;
    let (level_w, here_w) = if level_over_map {
        let here = (kit::button_label_width(p, "Here") + 18.0 * k).min(80.0 * k);
        let left = area.w - all_w - here - 24.0 * k;
        let one = (left / 2.0).clamp(LEVEL_W.0 * k, LEVEL_W.1 * k);
        all_w = all_w.min(area.w - 2.0 * one - here - 24.0 * k);
        (one, here)
    } else {
        (LEVEL_W.1 * k, 80.0 * k)
    };
    let level = if level_over_map {
        Rect::new(area.x + over, area.y + over, words + 2.0 * CHIP_PAD * k, h)
    } else {
        Rect::new(
            area.x + 146.0 * k,
            row + 4.0 * k,
            words,
            p.line_height(&text),
        )
    };
    let here = Rect::new(area.right() - all_w - 8.0 * k - here_w, row, here_w, h);
    let all_levels = Rect::new(area.right() - all_w, row + 2.0 * k, all_w, 22.0 * k);
    // The second: the World tab's zoom control, as wide as what shows and Markers leave room for.
    let second = row + 34.0 * k;
    let mut captions = vec![(aw::SPOILERS, aw::SPOILERS_TIP)];
    if rynthsuite {
        captions.push(("Route", "Shows the route open in the Navigation window."));
    }
    let boxes: Vec<f32> = captions
        .iter()
        .map(|(caption, _)| p.measure(&small, caption) + 28.0 * k)
        .collect();
    #[allow(clippy::cast_precision_loss)] // LINT-OK: one or two boxes.
    let (count, total) = (boxes.len() as f32, boxes.iter().sum::<f32>());
    let markers_w = kit::button_label_width(p, MARKERS) + 18.0 * k;
    let room = area.w - total - markers_w - 16.0 * k * (count + 1.0);
    let zoom_over_map = room < DUNGEON_ZOOM_W.0 * k;
    let (zoom, mut left, gap) = if zoom_over_map {
        let w = DUNGEON_ZOOM_W.0 * k;
        let gap = ((area.w - total - markers_w) / count).clamp(4.0 * k, 16.0 * k);
        let zoom = Rect::new(area.x + over, area.bottom() - over - h, w, h);
        (zoom, area.x, gap)
    } else {
        let zoom = Rect::new(area.x, second - 2.0 * k, room.min(DUNGEON_ZOOM_W.1 * k), h);
        (zoom, zoom.right() + 16.0 * k, 16.0 * k)
    };
    let mut switches = Vec::with_capacity(captions.len());
    for ((caption, tip), w) in captions.into_iter().zip(boxes) {
        switches.push((caption, tip, Rect::new(left, second, w, 22.0 * k)));
        left += w + gap;
    }
    DungeonBar {
        up: Rect::new(area.x, row, level_w, h),
        down: Rect::new(area.x + level_w + 6.0 * k, row, level_w, h),
        level,
        level_over_map,
        here,
        all_levels,
        zoom,
        zoom_over_map,
        switches,
        markers: Rect::new(area.right() - markers_w, second - 2.0 * k, markers_w, h),
    }
}

/// A backing for a control over the map: a dark fill in a thin rim.
fn chip(p: &mut Painter<'_>, r: Rect) {
    let k = p.scale.max(1.0);
    p.fill(r, CHIP_FILL);
    p.fill(Rect::new(r.x, r.y, r.w, k), CHIP_RIM);
    p.fill(Rect::new(r.x, r.bottom() - k, r.w, k), CHIP_RIM);
    p.fill(Rect::new(r.x, r.y, k, r.h), CHIP_RIM);
    p.fill(Rect::new(r.right() - k, r.y, k, r.h), CHIP_RIM);
}

/// Grid lines: each one's coordinate and where it stands on the screen.
type GridLines = Vec<(f64, f32)>;

/// The grid's lines in `view` drawn over `area`: east-west coordinates with where on the screen
/// each stands across, then north-south ones with where each stands down; at least
/// [`GRID_MIN`] points apart. They run on over the sea past the world's edges.
fn grid(view: &MapView, area: Rect, k: f32) -> (GridLines, GridLines) {
    let shown = view.shown();
    let per_unit = f64::from(area.w / shown.w) * PER_UNIT;
    let step = GRID_STEPS
        .into_iter()
        .find(|s| s * per_unit >= f64::from(GRID_MIN * k))
        .unwrap_or(100.0);
    let lines = |lo: f64, hi: f64| {
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a few hundred steps at most.
        let (a, b) = ((lo / step).ceil() as i64, (hi / step).floor() as i64);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: as above.
        (a..=b).map(|i| i as f64 * step).collect::<Vec<_>>()
    };
    let ew = |x: f32| (f64::from(x) - ORIGIN.0) / PER_UNIT;
    let ns = |y: f32| (ORIGIN.1 - f64::from(y)) / PER_UNIT;
    let across = lines(ew(shown.x), ew(shown.right()))
        .into_iter()
        .map(|e| (e, view.on_screen(area, map_pixel(0.0, e)).0))
        .collect();
    let down = lines(ns(shown.bottom()), ns(shown.y))
        .into_iter()
        .map(|n| (n, view.on_screen(area, map_pixel(n, 0.0)).1))
        .collect();
    (across, down)
}

/// A grid line's coordinate as the edges write it: `40N`, `5W`, `0`.
fn grid_text(v: f64, plus: &str, minus: &str) -> String {
    let whole = |v: f64| {
        let r = (v * 10.0).round() / 10.0;
        if r.fract() == 0.0 {
            format!("{r:.0}")
        } else {
            format!("{r:.1}")
        }
    };
    if v.abs() < 1e-9 {
        "0".to_owned()
    } else if v > 0.0 {
        format!("{}{plus}", whole(v))
    } else {
        format!("{}{minus}", whole(-v))
    }
}

impl Windows {
    /// Let the map's tiles go while its window is closed; the world is kept.
    pub(super) fn map_closed(&mut self, p: &Painter<'_>) {
        // The Navigation window's map draws from them too.
        if !self.map_view.tiles.is_empty() && !self.is_open(super::WindowId::Navigation) {
            self.map_view.let_tiles_go(p.art, f64::INFINITY);
        }
        self.map_view.pin = None;
        self.map_view.offer = None;
        self.map_view.menu = None;
        self.map_view.route_ask = None;
        self.dungeon.menu = None;
    }

    /// Whether `at` is on a control or a list over the map's picture `area`: the spawn regions
    /// shown.
    fn map_on_lists(&self, area: Rect, k: f32, at: (f32, f32)) -> bool {
        self.map_view
            .overlays
            .iter()
            .any(|r| r.contains(at.0, at.1))
            || (self.monsters_allowed
                && super::map_spawns::list_rect(area, k, self.monsters.picks.list.len())
                    .is_some_and(|(r, _)| r.contains(at.0, at.1)))
    }

    pub(super) fn map(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        let k = p.scale;
        p.fill(body, 0xFF2A_2418);
        // In a dungeon the window has a tab for the world and one for the dungeon.
        let body = if state.in_dungeon && state.allows_feature(crate::ui::dungeon::FEATURE) {
            let tabs = Rect::new(body.x + 8.0 * k, body.y + 4.0 * k, 240.0 * k, 28.0 * k);
            let mut at = usize::from(self.dungeon.showing);
            if kit::tabs_on(
                p,
                ctx,
                tabs,
                kit::window_page(p, body),
                &["World", "Dungeon"],
                &mut at,
            ) {
                self.dungeon.showing = at == 1;
            }
            let rest = Rect::new(body.x, body.y + 32.0 * k, body.w, body.h - 32.0 * k);
            if self.dungeon.showing {
                self.map_picture = None;
                self.map_view.menu = None;
                self.map_view.route_ask = None;
                self.map_dungeon(p, ctx, state, rest, out);
                return;
            }
            self.dungeon.menu = None;
            rest
        } else {
            body
        };
        // The picture fills the tab across, over the panel of controls, on whole pixels so what
        // lines up with its edges lines up to the pixel.
        let (area, panel) = map_split(body, k);
        self.map_view.bar.clear();
        self.map_view.settle(area);
        // A pan under way follows the pointer over the controls, which hide it from the picture.
        let pointer = ctx.input.mouse;
        let covered = self.map_menu_cover(p, ctx, state);
        let lay = map_layout(p, state, panel);
        self.map_view.overlays = lay.all();
        // Nothing on the picture sees the pointer while it is over a control.
        let over_control = covered.is_none()
            && self
                .map_view
                .overlays
                .iter()
                .any(|r| r.contains(ctx.input.mouse.0, ctx.input.mouse.1));
        let held = over_control.then(|| {
            let input = &mut *ctx.input;
            let held = (input.mouse, input.pressed, input.wheel);
            (input.mouse, input.pressed, input.wheel) = ((-1.0e6, -1.0e6), [false; 3], 0.0);
            held
        });
        // A press anywhere else in the window lets Create Waypoint go, back to a link's arrow.
        self.map_offer_pin(state);
        let offered = self.map_offer_rect(p, area);
        let mouse = ctx.input.mouse;
        if ctx.input.pressed[0]
            && ctx.input.hover(&body)
            && !offered.is_some_and(|r| r.contains(mouse.0, mouse.1))
        {
            self.map_view.offer = None;
            self.map_view.offer_button = None;
            self.map_offer_pin(state);
        }
        self.map_pointer(ctx, area, p.scale, pointer);
        self.draw_map(p, ctx, area);
        self.map_grid_lines(p, area);
        // The pad's focus starts on the map itself, none of its places chosen.
        {
            let input = &mut *ctx.input;
            input
                .nav
                .note(area, crate::ui::nav::Kind::Plain, &input.occluders);
            input.nav.home(area);
        }
        self.map_picture = Some(area);
        self.tell_map_presses(ctx, area, p.scale);
        self.map_spawns(p, ctx, state.wall, area);
        self.map_places(p, ctx, state, area);
        self.map_journal(p, ctx, state, area, out);
        self.map_corpse(p, ctx, state, area);
        self.map_pins(p, ctx, state, area);
        self.map_waypoint(p, ctx, state, area);
        if let Some(held) = held {
            let input = &mut *ctx.input;
            (input.mouse, input.pressed, input.wheel) = held;
        }
        self.map_spawn_list(p, ctx, area);
        let held = over_control.then(|| {
            let input = &mut *ctx.input;
            let held = (input.mouse, input.pressed, input.wheel);
            (input.mouse, input.pressed, input.wheel) = ((-1.0e6, -1.0e6), [false; 3], 0.0);
            held
        });
        let clicked = self.map_click(ctx, area, k);
        self.map_offer(p, ctx, state, area, clicked);
        self.map_menu_open(p.art, ctx, state, area, k);
        // The plugins' points and lines on the map.
        if !self.plugins.frame.marks.map.is_empty() {
            let view = &self.map_view;
            let place = |ns: f64, ew: f64| {
                let (x, y) = view.on_screen(area, map_pixel(ns, ew));
                Some((
                    pyreal_primitives::num::to_i32(x),
                    pyreal_primitives::num::to_i32(y),
                ))
            };
            let glyphs = pyreal_plugin_ui::marks::map_glyphs(&self.plugins.frame.marks.map, &place);
            p.list.push_clip(area);
            pyreal_plugin_ui::layer::glyphs(p, &glyphs);
            p.list.pop_clip();
        }
        if let Some((n, e)) = state.coords {
            self.map_player(p, area, (n, e), state.heading);
        }
        self.map_explore_go(ctx, state, (area, k), clicked.is_some(), out);
        self.map_grid_labels(p, area);
        if let Some(held) = held {
            let input = &mut *ctx.input;
            (input.mouse, input.pressed, input.wheel) = held;
        }
        self.map_overlays(p, ctx, state, (area, panel, &lay), out);
        // The marker's own tooltip over explore mode's.
        if let Some(tip) = self.map_view.waypoint_tip.take() {
            self.tip = Some(tip);
        }
        if let Some((mouse, pressed, wheel)) = covered {
            let input = &mut *ctx.input;
            (input.mouse, input.pressed, input.wheel) = (mouse, pressed, wheel);
        }
        self.map_menu(p, ctx, state, out);
        self.map_route_ask(p, ctx, state, area, out);
    }

    /// The controls in the panel under the map, where `lay` puts them: Reset Zoom, Here and the zoom
    /// slider, an administrator's Teleport, and Markers.
    fn map_overlays(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (area, panel, lay): (Rect, Rect, &MapLayout),
        out: &mut Outcome,
    ) {
        let k = p.scale;
        p.fill(Rect::new(panel.x, panel.y, panel.w, k.max(1.0)), PANEL_RULE);
        // Zoom: closer about the player while they are in view and otherwise about the view's
        // middle, a step at a time with minus and plus, or evenly by the times it magnifies along
        // the track; all the way out shows the whole map and the sea round it.
        let view = &mut self.map_view;
        let shown = view.shown();
        let anchor = state
            .coords
            .map(|(n, e)| map_pixel(f64::from(n), f64::from(e)))
            .filter(|(x, y)| shown.contains(*x, *y))
            .unwrap_or(view.centre);
        let most = most_zoom(area);
        // The magnifier's button shows the whole map again, and so does a right click on the zoom
        // control.
        let moved = view.moved();
        let reset = kit::button(p, ctx, lay.lens, "", moved) | ctx.input.right_clicked(&lay.zoom);
        let side = LENS * k;
        let glyph = Rect::new(
            (lay.lens.x + (lay.lens.w - side) / 2.0).round(),
            (lay.lens.y + (lay.lens.h - side) / 2.0).round(),
            side,
            side,
        );
        let colour = if moved {
            ctx.colours.text()
        } else {
            p.art.palette().label_disabled
        };
        glyphs::draw_strokes(p, glyphs::MAGNIFIER, glyph, colour);
        view.bar.push((RESET_ZOOM, lay.lens));
        if ctx.over(&lay.lens) {
            view.waypoint_tip = Some((RESET_ZOOM.to_owned(), vec![RESET_ZOOM_TIP.to_owned()]));
        }
        if reset {
            view.reset();
        }
        // Here brings the map to the player, or in Exploration Mode the camera, close enough to see
        // what is round them.
        let placed = state.coords.is_some();
        let go = kit::button(p, ctx, lay.here, "", placed);
        kit::glyph_label(p, ctx, lay.here, glyphs::TARGET, "", placed, false);
        view.bar.push((HERE, lay.here));
        if ctx.over(&lay.here) {
            view.waypoint_tip = Some((HERE.to_owned(), vec![HERE_TIP.to_owned()]));
        }
        if let (true, Some((n, e))) = (go, state.coords) {
            view.centre = map_pixel(f64::from(n), f64::from(e));
            view.zoom = view.zoom.max(JOURNAL_ZOOM);
        }
        let ln = pyreal_primitives::num::math::logf;
        let range = most / LEAST_ZOOM;
        let at = ln(view.zoom / LEAST_ZOOM) / ln(range).max(f32::EPSILON);
        let usable = (view.zoom > LEAST_ZOOM, view.zoom < most);
        match kit::step_slider(p, ctx, lay.zoom, at, usable) {
            Some(kit::StepSlide::Step(step)) => {
                let by = if step < 0 {
                    1.0 / BUTTON_STEP
                } else {
                    BUTTON_STEP
                };
                view.zoom_about(area, view.zoom * by, anchor);
            }
            Some(kit::StepSlide::To(t)) => {
                let zoom = LEAST_ZOOM * pyreal_primitives::num::math::powf(range, t);
                view.zoom_about(area, zoom, anchor);
            }
            None => {}
        }
        view.bar.push((ZOOM, lay.zoom));
        // Each end of the zoom control names what it does, and the track what a right click does.
        if ctx.over(&lay.zoom) {
            view.waypoint_tip = Some((ZOOM.to_owned(), vec![ZOOM_TIP.to_owned()]));
        }
        let (minus, plus) = kit::step_box_rects(lay.zoom);
        for (r, name) in [(minus, ZOOM_OUT), (plus, ZOOM_IN)] {
            if ctx.input.hover(&r) {
                view.waypoint_tip = Some((name.to_owned(), Vec::new()));
            }
        }
        // Markers opens the Options window on its Interface tab at the markers.
        view.bar.push((MARKERS, lay.markers));
        if ctx.over(&lay.markers) {
            view.waypoint_tip = Some((MARKERS.to_owned(), vec![MARKERS_TIP.to_owned()]));
        }
        if kit::button(p, ctx, lay.markers, MARKERS, true) {
            self.open_marker_options(ctx.time);
        }
        if let Some(r) = lay.teleport {
            self.map_teleport(p, ctx, state, (r, area), out);
        }
    }

    /// The lines of the game's coordinates across the picture, as far apart as the zoom keeps
    /// them readable.
    fn map_grid_lines(&self, p: &mut Painter<'_>, area: Rect) {
        let k = p.scale;
        let (ew, ns) = grid(&self.map_view, area, k);
        let line = k.max(1.0).round();
        p.list.push_clip(area);
        for (_, x) in &ew {
            p.fill(Rect::new(x.round(), area.y, line, area.h), GRID_LINE);
        }
        for (_, y) in &ns {
            p.fill(Rect::new(area.x, y.round(), area.w, line), GRID_LINE);
        }
        p.list.pop_clip();
    }

    /// Each grid line's coordinate on the picture's edges: east and west along the top and the
    /// bottom, north and south down either side, edged in black.
    fn map_grid_labels(&self, p: &mut Painter<'_>, area: Rect) {
        let k = p.scale;
        let (ew, ns) = grid(&self.map_view, area, k);
        let band = GRID_BAND * k;
        p.list.push_clip(area);
        let style = TextStyle::new(Family::Body, 11.0, GRID_TEXT).edge(0xFF00_0000);
        let lh = p.line_height(&style);
        let tick = |p: &mut Painter<'_>, r: Rect| p.fill(r, GRID_TEXT);
        // The sea past the world's edges has no coordinates.
        let off = |v: f64| v < WORLD.0 || v > WORLD.1;
        for (v, x) in &ew {
            if off(*v) || *x < area.x + band * 1.5 || *x > area.right() - band * 1.5 {
                continue;
            }
            let text = grid_text(*v, "E", "W");
            let w = p.measure(&style, &text);
            p.text(&style, x - w / 2.0, area.y + 4.0 * k, &text);
            p.text(&style, x - w / 2.0, area.bottom() - 4.0 * k - lh, &text);
            tick(p, Rect::new(x.round(), area.y, k.max(1.0), 4.0 * k));
            tick(
                p,
                Rect::new(x.round(), area.bottom() - 4.0 * k, k.max(1.0), 4.0 * k),
            );
        }
        for (v, y) in &ns {
            if off(*v) || *y < area.y + band * 1.5 || *y > area.bottom() - band * 1.5 {
                continue;
            }
            let text = grid_text(*v, "N", "S");
            let w = p.measure(&style, &text);
            p.text(&style, area.x + 6.0 * k, y - lh / 2.0, &text);
            p.text(&style, area.right() - 6.0 * k - w, y - lh / 2.0, &text);
            tick(p, Rect::new(area.x, y.round(), 4.0 * k, k.max(1.0)));
            tick(
                p,
                Rect::new(area.right() - 4.0 * k, y.round(), 4.0 * k, k.max(1.0)),
            );
        }
        p.list.pop_clip();
    }

    /// The right-click menu's rows for `menu`: on an item, Navigate (while RynthSuite is on;
    /// Navigation while on the way there), Share Location, Add to Journal (and Forget Corpse on
    /// the corpse); then Set Waypoint, Create Route and an administrator's Teleport Here. Each with
    /// why it is greyed.
    fn map_menu_rows(&self, state: &GameState, menu: &MapMenu) -> MenuRows {
        let mut rows = Vec::new();
        if let Some(item) = menu.item {
            if let Some(b) = self.navigate_button(&(&menu.waypoint()).into(), state) {
                rows.push((b.label, (!b.enabled).then_some(b.says)));
            }
            rows.push((SHARE_LOCATION, None));
            if item != MapItem::Page {
                rows.push((ADD_TO_JOURNAL, None));
            }
            if matches!(item, MapItem::Corpse(_)) {
                rows.push((FORGET_CORPSE, None));
            }
        }
        if menu.item != Some(MapItem::Waypoint) {
            rows.push((SET_WAYPOINT, None));
        }
        let why = if !self.rynthsuite {
            Some(ROUTE_NEEDS_RYNTHSUITE)
        } else if !self.offers(super::WindowId::Navigation) {
            Some(ROUTE_REFUSED)
        } else {
            None
        };
        rows.push((CREATE_ROUTE, why));
        let pin = match menu.item {
            Some(MapItem::Pin(slot)) => Some(slot),
            _ => None,
        };
        rows.extend(self.map_pin_rows(state, pin));
        if let Some(line) = menu.teleport.as_ref().filter(|_| state.is_admin) {
            rows.push((TELEPORT_HERE, line.as_ref().err().copied()));
        }
        rows
    }

    /// The open menu's rows and the box its list hangs from.
    fn map_menu_anchor(&self, p: &Painter<'_>, state: &GameState) -> Option<(MenuRows, Rect)> {
        let menu = self.map_view.menu.as_ref()?;
        let rows = self.map_menu_rows(state, menu);
        let k = p.scale;
        let style = TextStyle::new(Family::Body, 13.0, WHITE);
        let w = rows
            .iter()
            .map(|(name, _)| p.measure(&style, name))
            .fold(0.0, f32::max)
            + 28.0 * k;
        // Inside the map: opened up from the pointer when there is no room under it.
        let area = self
            .map_picture
            .unwrap_or(Rect::new(0.0, 0.0, p.screen.0, p.screen.1));
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
        let h = 24.0 * k * rows.len() as f32 + 6.0 * k;
        let x = menu.at.0.min(area.right() - w).max(area.x);
        let y = if menu.at.1 + 2.0 * k + h > area.bottom() {
            (menu.at.1 - h - 4.0 * k).max(area.y)
        } else {
            menu.at.1
        };
        Some((rows, Rect::new(x, y, w, 0.0)))
    }

    /// The open menu closed by a press off it or Escape, and gone in Exploration Mode or with a
    /// teleport armed. While it or Create Route's question is open the map is given no pointer, so nothing under it answers
    /// or names itself over it: what the pointer held.
    fn map_menu_cover(
        &mut self,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
    ) -> Option<((f32, f32), [bool; 3], f32)> {
        if self.admin.map_armed || state.explore.is_some() {
            self.map_view.menu = None;
            self.map_view.route_ask = None;
        }
        if self.map_view.route_ask.is_none() {
            let (rows, anchor) = self.map_menu_anchor(p, state)?;
            if kit::dropdown_dismissed(p, ctx, anchor, rows.len()) {
                self.map_view.menu = None;
                return None;
            }
        }
        let input = &mut *ctx.input;
        let held = (input.mouse, input.pressed, input.wheel);
        (input.mouse, input.pressed, input.wheel) = ((-1.0e6, -1.0e6), [false; 3], 0.0);
        Some(held)
    }

    /// What a right click at `mouse` on the picture is on: the link's arrow, the corpse, the
    /// waypoint, a pin, a journal page, a place, or the ground.
    fn map_item_at(&self, state: &GameState, area: Rect, mouse: (f32, f32)) -> Option<MapMenu> {
        let view = &self.map_view;
        let on = |r: Option<Rect>| r.is_some_and(|r| r.contains(mouse.0, mouse.1));
        // The corpse before a waypoint set on it, which would hide its Forget Corpse.
        let (place, name, item) = if on(view.pin_mark) {
            let (at, name) = view.pin.clone()?;
            (at, name, Some(MapItem::Place))
        } else if let Some((id, _)) = view.corpse_marks.iter().rev().find(|(_, r)| on(Some(*r))) {
            let w = self
                .waypoints
                .corpse
                .get(*id)?
                .corpse
                .waypoint(&state.name)?;
            ((w.ns, w.ew), w.name, Some(MapItem::Corpse(*id)))
        } else if on(view.waypoint_mark) {
            let w = self.waypoints.active.clone()?;
            ((w.ns, w.ew), w.name, Some(MapItem::Waypoint))
        } else if let Some((slot, w)) = self.map_pin_at(mouse) {
            ((w.ns, w.ew), w.name, Some(MapItem::Pin(slot)))
        } else if let Some((at, name)) = view.page_pointed.clone() {
            (at, Some(name), Some(MapItem::Page))
        } else if let Some(at) = view.pointed {
            (at, view.pointed_name.clone(), Some(MapItem::Place))
        } else {
            let (x, y) = view.on_picture(area, mouse);
            (map_place(x, y)?, None, None)
        };
        Some(MapMenu {
            at: mouse,
            place,
            name,
            item,
            teleport: None,
        })
    }

    /// A right click on the picture opens the menu there, never in Exploration Mode or with a
    /// teleport armed.
    fn map_menu_open(
        &mut self,
        art: &Art,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        k: f32,
    ) {
        let mouse = ctx.input.mouse;
        if self.admin.map_armed
            || state.explore.is_some()
            || self.map_view.menu.is_some()
            || self.map_on_lists(area, k, mouse)
            || !ctx.input.right_clicked(&area)
        {
            return;
        }
        let mut menu = self.map_item_at(state, area, mouse);
        if let Some(m) = menu.as_mut().filter(|_| state.is_admin) {
            m.teleport = Some(super::map_teleport::outdoor_line(art, m.place));
        }
        let view = &mut self.map_view;
        view.menu = menu;
        view.offer = None;
        view.offer_button = None;
        view.press = None;
        view.drag = None;
    }

    /// The open menu, over everything in the window; a greyed row says why, and a choice acts.
    fn map_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        out: &mut Outcome,
    ) {
        self.map_view.menu_rows.clear();
        let Some((rows, anchor)) = self.map_menu_anchor(p, state) else {
            return;
        };
        let k = p.scale;
        let list = kit::dropdown_list_rect(p, anchor, rows.len());
        let row_h = 24.0 * k;
        for (i, &(name, why)) in rows.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few rows.
            let y = list.y + 3.0 * k + i as f32 * row_h;
            let r = Rect::new(list.x + 3.0 * k, y, list.w - 6.0 * k, row_h);
            self.map_view.menu_rows.push((name, r, why));
        }
        let names: Vec<&str> = rows.iter().map(|(name, _)| *name).collect();
        let greyed: Vec<bool> = rows.iter().map(|(_, why)| why.is_some()).collect();
        let mut top = 0;
        let (chosen, hovered) =
            kit::dropdown_list_greyed(p, ctx, anchor, &names, usize::MAX, &mut top, &greyed);
        // A greyed row says why, and Navigate what it does.
        if let Some(&(name, why)) = hovered.and_then(|i| rows.get(i)) {
            let says = why.or(match name {
                NAVIGATE => Some(crate::ui::travel::NAVIGATE_SAYS),
                NAVIGATION => Some(crate::ui::travel::NAVIGATION_SAYS),
                _ => None,
            });
            if let Some(says) = says {
                self.tip = Some((name.to_owned(), vec![says.to_owned()]));
            }
        }
        let Some(&(choice, None)) = chosen.and_then(|i| rows.get(i)) else {
            return;
        };
        let Some(menu) = self.map_view.menu.take() else {
            return;
        };
        self.map_choose(p.art, state, choice, &menu, ctx.time, out);
    }

    /// What a choice on the menu does, at the place it was opened on.
    fn map_choose(
        &mut self,
        art: &Art,
        state: &GameState,
        choice: &str,
        menu: &MapMenu,
        now: f64,
        out: &mut Outcome,
    ) {
        use crate::ui::waypoint as wp;
        let (ns, ew) = menu.place;
        let here = menu.waypoint();
        match choice {
            NAVIGATE if self.navigation.view.dirty => {
                self.map_view.route_ask = Some((menu.place, menu.at));
                self.map_view.route_ask_navigate = Some(here.label());
            }
            NAVIGATE | NAVIGATION => self.navigate_pressed((&here).into(), state, now, out),
            SHARE_LOCATION => out.chat_paste = Some(wp::share_text(&here)),
            ADD_TO_JOURNAL => {
                out.requests
                    .push(pyreal_client_contract::UiRequest::Journal(
                        pyreal_client_contract::journal::JournalAction::NewPageAt {
                            title: here.label(),
                            ns,
                            ew,
                        },
                    ));
                self.open(super::WindowId::Journal, now);
                self.show_journal_tab(super::JournalTab::Notebook);
            }
            FORGET_CORPSE => {
                if let Some(MapItem::Corpse(id)) = menu.item {
                    self.waypoints.corpse.forget(id);
                    self.map_view.corpse_marks.retain(|(other, _)| *other != id);
                }
            }
            SET_WAYPOINT => {
                self.waypoints.set(here);
                let view = &mut self.map_view;
                if view.pin.as_ref().is_some_and(|(pin, _)| *pin == menu.place) {
                    view.pin = None;
                    view.offer = None;
                }
            }
            CREATE_ROUTE if self.navigation.view.dirty => {
                self.map_view.route_ask = Some((menu.place, menu.at));
                self.map_view.route_ask_navigate = None;
            }
            CREATE_ROUTE => self.map_create_route(art, menu.place, now),
            TELEPORT_HERE if state.is_admin => {
                if let Some(Ok(line)) = &menu.teleport {
                    self.admin.send(std::slice::from_ref(line), None, now, out);
                }
            }
            _ => {
                let pin = match menu.item {
                    Some(MapItem::Pin(slot)) => Some(slot),
                    _ => None,
                };
                self.map_pin_choose(choice, menu, pin, now, out);
            }
        }
    }

    /// Create Route's and Navigate's question, where the menu was, while the route open in the
    /// Navigation window has unsaved changes: Drop Them makes the new route, and Cancel or Escape
    /// keeps the old.
    fn map_route_ask(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        self.map_view.route_ask_buttons.clear();
        let Some((place, at)) = self.map_view.route_ask else {
            return;
        };
        let k = p.scale;
        let style = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let words = format!("Drop the unsaved changes to {}?", self.navigation.view.name);
        let (bw, bh, pad) = (96.0 * k, 26.0 * k, 10.0 * k);
        // In as many lines as the map is wide enough for.
        let least = 2.0 * bw + 3.0 * pad;
        let words = p.wrap(&style, &words, (area.w - 2.0 * pad).max(least - 2.0 * pad));
        let wide = words
            .iter()
            .map(|line| p.measure(&style, line))
            .fold(0.0, f32::max);
        let w = (wide + 2.0 * pad).max(least);
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few lines.
        let h = 22.0 * k * words.len() as f32 + bh + 3.0 * pad;
        let x = at.0.min(area.right() - w).max(area.x);
        let y = at.1.min(area.bottom() - h).max(area.y);
        let r = Rect::new(x, y, w, h);
        ctx.input.popup(r);
        let pal = *p.art.palette();
        p.fill(r, pal.list_ground);
        kit::plain_ground(p, r);
        let mut y = r.y + pad;
        for line in &words {
            p.text(&style, r.x + pad, y, line);
            y += 22.0 * k;
        }
        let row = r.bottom() - pad - bh;
        let yes = Rect::new(r.right() - 2.0 * bw - 2.0 * pad, row, bw, bh);
        let no = Rect::new(r.right() - bw - pad, row, bw, bh);
        self.map_view.route_ask_buttons = vec![(DROP_THEM, yes), (CANCEL, no)];
        if kit::button_danger(p, ctx, yes, DROP_THEM, true) {
            self.map_view.route_ask = None;
            match self.map_view.route_ask_navigate.take() {
                Some(name) => {
                    let to = crate::ui::travel::Destination {
                        name,
                        ns: place.0,
                        ew: place.1,
                    };
                    self.navigate(to, state, ctx.time, out);
                }
                None => self.map_create_route(p.art, place, ctx.time),
            }
        } else if kit::button(p, ctx, no, CANCEL, true)
            || ctx.input.take_key(crate::ui::input::vk::ESCAPE)
        {
            self.map_view.route_ask = None;
        }
    }

    /// Create Route: RynthSuite's Navigation window opened on a new route whose first step is
    /// `(ns, ew)`, on the ground there.
    fn map_create_route(&mut self, art: &Art, (ns, ew): (f64, f64), now: f64) {
        use super::automation::CombatRequest;
        use super::navigation::{MapSpot, NavAt, NavRequest};
        let Some(at) = position_at(ns, ew) else {
            return;
        };
        let (cell, local) = (at.cell.0, at.frame.origin);
        let up = ground_height(art, &at).unwrap_or(local.z);
        let block = |b: u32, m: f32| f64::from(b) * 192.0 + f64::from(m);
        let spot = MapSpot::of(
            block(cell >> 24, local.x),
            block((cell >> 16) & 0xFF, local.y),
            f64::from(up),
        );
        self.open(super::WindowId::Navigation, now);
        for ask in [NavRequest::New, NavRequest::AddOnMap(spot, NavAt::End)] {
            self.automation.combat_request(CombatRequest::Nav(ask));
        }
    }

    /// The Dungeon tab: the level shown as far as it is explored, or whole with Spoilers on, and the
    /// levels behind it faint, with what the game has sent and the route open in the Navigation window, as
    /// RynthSuite's Dungeon Map draws them. Up and Down step through the levels, a drag pans, the
    /// wheel and the slider zoom, and the icon at the top right turns the map to the player.
    fn map_dungeon(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
        out: &mut Outcome,
    ) {
        use crate::ui::{dungeon_marks as marks, dungeon_view as dv};
        let k = p.scale;
        self.dungeon.menu_row = None;
        if !state.is_admin {
            self.dungeon.menu = None;
        }
        self.dungeon.controls.clear();
        self.dungeon.steps.clear();
        self.dungeon.corpse_stones.clear();
        let area = Rect::new(
            body.x + 12.0 * k,
            body.y + 8.0 * k,
            body.w - 24.0 * k,
            body.h - 78.0 * k,
        );
        kit::well(p, area.inset(-4.0 * k));
        p.fill(area, 0xFF2D_2825);
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let Some(floors) = self
            .dungeon
            .floors
            .clone()
            .filter(|f| state.cell.is_some_and(|c| u32::from(f.block) == c >> 16))
        else {
            p.text_in(&text, area, Align::Centre, "Reading the dungeon's rooms.");
            self.dungeon.menu = None;
            return;
        };
        let covered = self.map_dungeon_menu_cover(p, ctx, area);
        let (x, y, z) = state.local.unwrap_or((0.0, 0.0, 0.0));
        let player = self.dungeon.level_of_player(state.cell, z);
        let level = self.dungeon.sight.level_shown(&floors, player);
        let shows = self.dungeon.shows;
        let seen = self.dungeon.seen(&floors);
        let open = self.dungeon.levels_open(&floors, player);
        let bar = dungeon_bar(p, area, place_among(&open, level), self.rynthsuite);
        let turn = Rect::new(
            area.right() - 34.0 * k,
            area.y + 6.0 * k,
            28.0 * k,
            28.0 * k,
        );
        self.dungeon.controls.push(("rotate", turn));
        let legend = dv::legend_rect(area, 28.0 * k, 6.0 * k);
        self.dungeon.controls.push(("legend", legend));
        let mouse = ctx.input.mouse;
        let free = ctx.over(&area)
            && !turn.contains(mouse.0, mouse.1)
            && !legend.contains(mouse.0, mouse.1)
            && !self
                .dungeon
                .legend_at
                .is_some_and(|r| r.contains(mouse.0, mouse.1))
            && !bar.over_map().any(|r| r.contains(mouse.0, mouse.1));
        // The view: the wheel zooms, a drag pans, and the player is followed until then.
        if free {
            self.dungeon.sight.wheel(ctx.input.wheel);
        }
        let heading = if shows.rotate { state.heading } else { 0.0 };
        let view = |sight: &dv::Sight| {
            dv::View::of(
                &floors,
                area,
                sight.centre.unwrap_or((x, y)),
                sight.zoom,
                heading,
            )
        };
        if ctx.input.pressed[0] && free {
            self.dungeon.drag = Some(mouse);
        }
        if let Some((mx, my)) = self.dungeon.drag {
            if ctx.input.down[0] {
                // A click that doesn't move leaves the view following the player.
                if mouse != (mx, my) {
                    let at = view(&self.dungeon.sight);
                    self.dungeon.sight.pan(&at, (mouse.0 - mx, mouse.1 - my));
                }
                self.dungeon.drag = Some(mouse);
            } else {
                self.dungeon.drag = None;
            }
        }
        let scene = dv::Scene {
            floors: &floors,
            view: view(&self.dungeon.sight),
            area,
            level,
            player,
            shows,
            seen: seen.as_deref(),
            k,
            pointer: free.then_some(mouse),
        };
        p.list.push_clip(area);
        dv::picture(p, &mut self.dungeon, &scene);
        let stair = dv::stairs(&scene);
        let lie = dv::corpse_spots(&floors, &self.waypoints.corpse);
        let (named, live) = dv::marks(p, &scene, state, self.options_page.awareness, &lie);
        let (stones, stone_tip) = dv::corpses(
            p,
            &scene,
            state,
            &self.waypoints.corpse,
            self.options_page.awareness,
        );
        let nav = &self.navigation.view;
        let placed = if self.rynthsuite {
            dv::placed(&scene, nav)
        } else {
            Vec::new()
        };
        let hovered = scene
            .pointer
            .and_then(|m| dv::nearest(&placed, &scene.view, m, 8.0 * k));
        self.dungeon.steps = dv::route(
            p,
            &scene,
            nav,
            &placed,
            dv::RouteMarks {
                hovered: hovered.map(|s| s.index),
                ..dv::RouteMarks::default()
            },
        );
        let place = marks::draw(p, &scene, &self.dungeon.places, &live, state.standing());
        dv::you(p, &scene, state);
        p.list.pop_clip();
        self.dungeon.corpse_stones = stones;
        let on_stone = hovered.is_none() && stone_tip.is_some();
        // An administrator's right click anywhere else offers Teleport Here.
        if state.is_admin && free && !on_stone && ctx.input.right_clicked(&area) {
            let spot = scene.view.under(mouse);
            let line = super::map_teleport::dungeon_line(&scene, spot);
            self.dungeon.menu = Some((mouse, line));
        }
        if let Some(s) = hovered {
            self.tip = Some(dv::step_tip(nav, &floors, &s));
        } else if let Some((id, tip)) = stone_tip {
            self.tip = Some(tip);
            // A right click on the stone forgets the corpse, as on the radar.
            if ctx.input.right_clicked(&area) {
                self.waypoints.corpse.forget(id);
            }
        } else if let Some(tip) = named {
            self.tip = Some(tip);
        } else if let Some(tip) = place {
            self.tip = Some(tip);
        } else if let Some(name) = stair {
            self.tip = Some((name, Vec::new()));
        }
        if kit::button_lit(p, ctx, turn, "", true, shows.rotate) {
            self.dungeon.shows.rotate = !shows.rotate;
        }
        kit::glyph_label(p, ctx, turn, glyphs::TURN, "", true, shows.rotate);
        if ctx.input.hover(&turn) {
            let tip = if shows.rotate {
                "Turned to the way you face. Click for north up."
            } else {
                "North is up. Click to turn the map to the way you face."
            };
            self.tip = Some(("Rotate".to_owned(), vec![tip.to_owned()]));
        }
        if kit::button_lit(p, ctx, legend, "?", true, shows.legend) {
            self.dungeon.shows.legend = !shows.legend;
        }
        let kept = self.dungeon.shows.legend;
        self.dungeon.legend_at = (kept || ctx.input.hover(&legend)).then(|| {
            let corner = (legend.x - 6.0 * k, legend.y);
            let note = marks::own_way(state.server_id.as_deref());
            let radar = self.options_page.awareness;
            marks::legend(p, &scene, &self.dungeon.places, radar, corner, note)
        });
        self.map_dungeon_bar(p, ctx, &bar, (&open, level), out);
        if let Some((mouse, pressed, wheel)) = covered {
            let input = &mut *ctx.input;
            (input.mouse, input.pressed, input.wheel) = (mouse, pressed, wheel);
        }
        self.map_dungeon_menu(p, ctx, area, out);
    }

    /// Where the Dungeon tab's menu opened at `at` hangs from, inside the map `area`: opened up
    /// from the pointer when there is no room under it.
    fn map_dungeon_menu_anchor(p: &Painter<'_>, at: (f32, f32), area: Rect) -> Rect {
        let k = p.scale;
        let style = TextStyle::new(Family::Body, 13.0, WHITE);
        let w = p.measure(&style, TELEPORT_HERE) + 28.0 * k;
        let h = 24.0 * k + 6.0 * k;
        let x = at.0.min(area.right() - w).max(area.x);
        let y = if at.1 + 2.0 * k + h > area.bottom() {
            (at.1 - h - 4.0 * k).max(area.y)
        } else {
            at.1
        };
        Rect::new(x, y, w, 0.0)
    }

    /// The Dungeon tab's open menu closed by a press off it or Escape; while it is open the map
    /// is given no pointer: what the pointer held.
    fn map_dungeon_menu_cover(
        &mut self,
        p: &Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
    ) -> Option<((f32, f32), [bool; 3], f32)> {
        let (at, _) = self.dungeon.menu.as_ref()?;
        let anchor = Self::map_dungeon_menu_anchor(p, *at, area);
        if kit::dropdown_dismissed(p, ctx, anchor, 1) {
            self.dungeon.menu = None;
            return None;
        }
        let input = &mut *ctx.input;
        let held = (input.mouse, input.pressed, input.wheel);
        (input.mouse, input.pressed, input.wheel) = ((-1.0e6, -1.0e6), [false; 3], 0.0);
        Some(held)
    }

    /// The Dungeon tab's menu: Teleport Here, greyed with why where the spot has no floor.
    fn map_dungeon_menu(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        area: Rect,
        out: &mut Outcome,
    ) {
        let Some((at, line)) = self.dungeon.menu.clone() else {
            return;
        };
        let k = p.scale;
        let anchor = Self::map_dungeon_menu_anchor(p, at, area);
        let list = kit::dropdown_list_rect(p, anchor, 1);
        let why = line.as_ref().err().copied();
        let row = Rect::new(
            list.x + 3.0 * k,
            list.y + 3.0 * k,
            list.w - 6.0 * k,
            24.0 * k,
        );
        self.dungeon.menu_row = Some((row, why));
        let mut top = 0;
        let (chosen, hovered) = kit::dropdown_list_greyed(
            p,
            ctx,
            anchor,
            &[TELEPORT_HERE],
            usize::MAX,
            &mut top,
            &[why.is_some()],
        );
        if let (Some(_), Some(why)) = (hovered, why) {
            self.tip = Some((TELEPORT_HERE.to_owned(), vec![why.to_owned()]));
        }
        if let (Some(_), Ok(line)) = (chosen, line) {
            self.dungeon.menu = None;
            self.admin.send(&[line], None, ctx.time, out);
        }
    }

    /// The Dungeon tab's two rows under the map: the levels, Here and Show All Levels; the zoom,
    /// what shows and the Markers button. `bar` says where each stands.
    fn map_dungeon_bar(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        bar: &DungeonBar,
        (open, shown): (&[usize], usize),
        out: &mut Outcome,
    ) {
        let (n, level) = place_among(open, shown);
        let k = p.scale;
        let text = TextStyle::new(Family::Body, 14.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 12.0, ctx.colours.text()).edge(ctx.colours.edge());
        let (up, down) = (bar.up, bar.down);
        self.dungeon.controls.push(("up", up));
        self.dungeon.controls.push(("down", down));
        let (can_up, can_down) = (level + 1 < n, level > 0);
        if kit::button(p, ctx, up, "", can_up) {
            self.dungeon.sight.step(shown, true, open);
        }
        kit::glyph_label(p, ctx, up, glyphs::UP_ARROW, "", can_up, false);
        if kit::button(p, ctx, down, "", can_down) {
            self.dungeon.sight.step(shown, false, open);
        }
        kit::glyph_label(p, ctx, down, glyphs::DOWN_ARROW, "", can_down, false);
        for (r, tip) in [(up, "Up one level"), (down, "Down one level")] {
            if ctx.input.hover(&r) {
                self.tip = Some((tip.to_owned(), Vec::new()));
            }
        }
        self.dungeon.controls.push(("level", bar.level));
        let words = level_words(n, level);
        if bar.level_over_map {
            chip(p, bar.level);
            p.text_in(&text, bar.level, Align::Centre, &words);
        } else {
            p.text(&text, bar.level.x, bar.level.y, &words);
        }
        self.dungeon.controls.push(("here", bar.here));
        if kit::button_lit(p, ctx, bar.here, "Here", true, self.dungeon.sight.is_here()) {
            self.dungeon.sight.here();
        }
        let r = bar.all_levels;
        self.dungeon.controls.push(("all levels", r));
        let fitted = p.fit(&small, ALL_LEVELS, r.w - 28.0 * k);
        let shows = &mut self.dungeon.shows;
        if let Some(now) = kit::check_row(p, ctx, r, shows.all_levels, &small, &fitted) {
            shows.all_levels = now;
        }
        self.tip_when_cut(ctx, r, ALL_LEVELS, fitted != ALL_LEVELS);
        let slider = bar.zoom;
        self.dungeon.controls.push(("zoom", slider));
        let sight = &mut self.dungeon.sight;
        let (least, most) = crate::ui::dungeon_view::ZOOM;
        let usable = (sight.zoom > least, sight.zoom < most);
        match kit::step_slider(p, ctx, slider, sight.along(), usable) {
            Some(kit::StepSlide::Step(step)) => sight.wheel(step as f32),
            Some(kit::StepSlide::To(t)) => sight.set_along(t),
            None => {}
        }
        let (minus, plus) = kit::step_box_rects(slider);
        if ctx.input.hover(&minus) {
            self.tip = Some((ZOOM_OUT.to_owned(), Vec::new()));
        } else if ctx.input.hover(&plus) {
            self.tip = Some((ZOOM_IN.to_owned(), Vec::new()));
        } else if ctx.input.hover(&slider) {
            self.tip = Some((
                "Zoom".to_owned(),
                vec!["From the whole dungeon up to eight times nearer.".to_owned()],
            ));
        }
        for &(caption, tip, r) in &bar.switches {
            self.dungeon.controls.push((caption, r));
            let route = caption == "Route";
            let on = if route {
                &mut self.dungeon.shows.route
            } else {
                &mut self.dungeon.spoilers
            };
            if let Some(now) = kit::check_row(p, ctx, r, *on, &small, caption) {
                *on = now;
                if !route {
                    out.settings
                        .push((aw::SPOILERS_KEY.into(), now.to_string()));
                }
            }
            if ctx.input.hover(&r) {
                self.tip = Some((caption.to_owned(), vec![tip.to_owned()]));
            }
        }
        let r = bar.markers;
        self.dungeon.controls.push(("markers", r));
        if kit::button(p, ctx, r, MARKERS, true) {
            self.open_marker_options(ctx.time);
        }
        if ctx.input.hover(&r) {
            self.tip = Some((
                MARKERS.to_owned(),
                vec!["Opens the Interface settings, where the markers are chosen.".to_owned()],
            ));
        }
    }

    /// In explore mode a click on the picture that does not pan moves the camera there, onto the
    /// place under the pointer if there is one.
    fn map_explore_go(
        &mut self,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        (area, k): (Rect, f32),
        still: bool,
        out: &mut Outcome,
    ) {
        const GO: &str = "Click to go there.";
        if state.explore.is_none() || !ctx.input.hover(&area) {
            return;
        }
        let mouse = ctx.input.mouse;
        if self.map_on_lists(area, k, mouse) {
            return;
        }
        let view = &mut self.map_view;
        let (x, y) = view.on_picture(area, mouse);
        let Some(at) = view.pointed.or_else(|| map_place(x, y)) else {
            return;
        };
        match &mut self.tip {
            Some((_, lines)) if view.pointed.is_some() => lines.push(GO.to_owned()),
            _ => {
                #[allow(clippy::cast_possible_truncation)]
                // LINT-OK: a coordinate within the world.
                let here = coords_text(at.0 as f32, at.1 as f32);
                self.tip = Some((here, vec![GO.to_owned()]));
            }
        }
        if still {
            out.explore
                .push(pyreal_client_runtime::explore::Ask::Go(at.0, at.1));
        }
    }

    /// A press on the picture let go where it began: a click, where it was, and no pan.
    fn map_click(&mut self, ctx: &Ctx<'_>, area: Rect, k: f32) -> Option<(f32, f32)> {
        let press = if ctx.input.released[0] {
            self.map_view.press.take()
        } else {
            None
        }?;
        let mouse = ctx.input.mouse;
        let still = hypotf(press.0 - mouse.0, press.1 - mouse.1) <= CLICK_SLOP * k;
        (still && ctx.input.hover(&area)).then_some(mouse)
    }

    /// Open the map on a place written as a link, an arrow standing on it with Create Waypoint
    /// beside it, named `name`.
    pub(super) fn show_place_on_map(&mut self, at: (f64, f64), name: Option<String>, now: f64) {
        self.show_on_map(at.0, at.1, now);
        self.map_view.pin = Some((at, name));
        self.map_view.offer = None;
    }

    /// Offer Create Waypoint at a link's arrow while nothing else is offered, unless the player
    /// stands there, the waypoint is there already, a teleport is armed or Exploration Mode is up.
    fn map_offer_pin(&mut self, state: &GameState) {
        let view = &mut self.map_view;
        let pin = view.pin.as_ref().filter(|_| view.offer.is_none());
        let Some((at, _)) = pin.filter(|_| state.explore.is_none()) else {
            return;
        };
        let here = crate::ui::waypoint::Waypoint {
            ns: at.0,
            ew: at.1,
            name: None,
        };
        let near = |from: (f64, f64)| here.way_from(from).1 <= crate::ui::waypoint::ARRIVED_METRES;
        let followed = self
            .waypoints
            .active
            .as_ref()
            .is_some_and(|w| near((w.ns, w.ew)));
        if !self.admin.map_armed && !state.here.is_some_and(near) && !followed {
            view.offer.clone_from(&view.pin);
        }
    }

    /// Where Create Waypoint stands beside the place it is offered at, inside the picture; `None`
    /// with nothing offered or the place out of view.
    fn map_offer_rect(&mut self, p: &Painter<'_>, area: Rect) -> Option<Rect> {
        let k = p.scale;
        let view = &mut self.map_view;
        let r = view.offer.as_ref().and_then(|((ns, ew), _)| {
            let (x, y) = view.on_screen(area, map_pixel(*ns, *ew));
            if !area.contains(x, y) {
                return None;
            }
            let (w, h, gap) = (
                kit::button_label_width(p, CREATE_WAYPOINT) + 18.0 * k,
                26.0 * k,
                12.0 * k,
            );
            let bx = if x + gap + w <= area.right() {
                x + gap
            } else {
                x - gap - w
            };
            let by = (y - h / 2.0).clamp(area.y, area.bottom() - h);
            Some(Rect::new(bx, by, w, h))
        });
        view.offer_button = r;
        r
    }

    /// A link's arrow, and Create Waypoint: offered at the arrow when it is clicked, never in
    /// Exploration Mode. Choosing it sets the waypoint there.
    fn map_offer(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        clicked: Option<(f32, f32)>,
    ) {
        use crate::ui::waypoint as wp;
        let k = p.scale;
        let view = &mut self.map_view;
        view.pin_mark = None;
        if let Some(((ns, ew), name)) = view.pin.clone() {
            let (px, py) = view.on_screen(area, map_pixel(ns, ew));
            if area.contains(px, py) {
                let side = PIN_UNITS * k;
                #[allow(clippy::cast_precision_loss)]
                let tip = ARROW[0].1 / ARROW_SIDE as f32 * side;
                let dst = Rect::new(px - side / 2.0, py - tip, side, side);
                if let Some(arrow) = p.art.cached(PIN_KEY, || Some(arrow_image(PIN_FILL))) {
                    p.list.push_clip(area);
                    p.sprite(&arrow, dst, WHITE);
                    p.list.pop_clip();
                }
                view.pin_mark = Some(dst);
                if ctx.over(&dst) {
                    let here = coords_text_f64((ns, ew));
                    view.waypoint_tip = Some(match name.clone() {
                        Some(name) => (name, vec![here]),
                        None => (here, Vec::new()),
                    });
                }
            }
        }
        if self.admin.map_armed || state.explore.is_some() {
            view.offer = None;
        } else if clicked.is_some_and(|at| view.pin_mark.is_some_and(|r| r.contains(at.0, at.1))) {
            view.offer.clone_from(&view.pin);
        }
        let Some((at, name)) = self.map_view.offer.clone() else {
            self.map_view.offer_button = None;
            return;
        };
        let Some(r) = self.map_offer_rect(p, area) else {
            return;
        };
        if kit::button(p, ctx, r, CREATE_WAYPOINT, true) {
            self.waypoints.set(wp::Waypoint {
                ns: at.0,
                ew: at.1,
                name,
            });
            let view = &mut self.map_view;
            if view.pin.as_ref().is_some_and(|(pin, _)| *pin == at) {
                view.pin = None;
            }
            view.offer = None;
            view.offer_button = None;
        }
    }

    /// Open the map on a place, close enough to see what is round it.
    pub(super) fn show_on_map(&mut self, ns: f64, ew: f64, now: f64) {
        self.open(super::WindowId::Map, now);
        self.map_view.centre = map_pixel(ns, ew);
        self.map_view.zoom = self.map_view.zoom.max(JOURNAL_ZOOM);
    }

    /// The journal's pages with a place, unless Journal Entries is unticked under Marker
    /// Visibility: an orange quill and the page's name each, its notes' first line under the
    /// pointer, and a click opens the page.
    fn map_journal(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        out: &mut Outcome,
    ) {
        self.map_view.page_pointed = None;
        if !self.options_page.awareness.shows_journal_entries() {
            return;
        }
        let k = p.scale;
        let small = TextStyle::new(Family::Body, 11.0, ctx.colours.text()).edge(ctx.colours.edge());
        let side = JOURNAL_MARK * k;
        let mut open = None;
        p.list.push_clip(area);
        for page in state.journal.pages.iter().filter(|pg| pg.location_set) {
            let at = self.map_view.on_screen(area, map_pixel(page.ns, page.ew));
            if !area.contains(at.0, at.1) {
                continue;
            }
            let mark = Rect::new(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
            glyphs::draw_edged(
                p,
                glyphs::QUILL,
                mark,
                JOURNAL_COLOUR,
                JOURNAL_EDGE,
                k,
                true,
            );
            let name = if page.name().is_empty() {
                format!("Page {}", page.page_number)
            } else {
                page.name().to_owned()
            };
            p.text(&small, mark.right() + 3.0 * k, at.1 - 7.0 * k, &name);
            let reach = mark.inset(-3.0 * k);
            if ctx.over(&reach) {
                #[allow(clippy::cast_possible_truncation)]
                // LINT-OK: a coordinate within the world.
                let mut lines = vec![coords_text(page.ns as f32, page.ew as f32)];
                if let Some(first) = page.notes.lines().find(|l| !l.trim().is_empty()) {
                    lines.insert(0, first.to_owned());
                }
                lines.push("Click to open the page.".to_owned());
                lines.push(MENU_TIP.to_owned());
                self.map_view.page_pointed = Some(((page.ns, page.ew), name.clone()));
                self.map_view.waypoint_tip = Some((name, lines));
                if ctx.input.clicked(&reach) {
                    open = Some(page.page_number);
                }
            }
        }
        p.list.pop_clip();
        if let Some(page) = open {
            self.map_view.press = None;
            self.map_view.drag = None;
            self.open_notebook_page(page, ctx.time, out);
        }
    }

    /// The corpses on the map, each stone's foot on the place the player died: a click on one sets
    /// the waypoint there, and its menu forgets it.
    fn map_corpse(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
    ) {
        use crate::ui::corpse as cp;
        let k = p.scale;
        self.map_view.corpse_marks.clear();
        if !self.options_page.awareness.shows_your_corpse() {
            return;
        }
        let Some(mark) = p.art.cached(cp::MARK_KEY, || Some(cp::mark_image())) else {
            return;
        };
        let side = CORPSE_UNITS * k;
        // The newest last, so it is drawn over the others and pointed at first.
        let mut pointed = None;
        p.list.push_clip(area);
        for m in self.waypoints.corpse.shown() {
            let c = m.corpse;
            let (px, py) = self.map_view.on_screen(area, map_pixel(c.ns, c.ew));
            if c.in_dungeon || !area.contains(px, py) {
                continue;
            }
            let dst = Rect::new(px - side / 2.0, py - side * cp::MARK_FOOT, side, side);
            p.sprite(&mark, dst, WHITE);
            self.map_view.corpse_marks.push((m.id, dst));
            if ctx.over(&dst) {
                pointed = Some((dst, c));
            }
        }
        p.list.pop_clip();
        let Some((dst, c)) = pointed else {
            return;
        };
        let mut lines = vec![coords_text_f64((c.ns, c.ew))];
        if let Some(here) = state.here.filter(|_| !state.in_dungeon) {
            let away = crate::ui::waypoint::distance_text(c.metres_from(here));
            lines.push(format!("{away} away."));
        }
        let followed = c.is_followed(self.waypoints.active.as_ref());
        if !followed {
            lines.push("Click to set a waypoint to it.".to_owned());
        }
        lines.push(MENU_TIP.to_owned());
        self.map_view.waypoint_tip = Some(("Your corpse".to_owned(), lines));
        if !followed && ctx.input.clicked(&dst) {
            if let Some(w) = c.waypoint(&state.name) {
                self.waypoints.set(w);
            }
            self.map_view.press = None;
            self.map_view.drag = None;
        }
    }

    /// The waypoint on the map: a double click on the picture sets it there (on the place under
    /// the pointer, named for it, when there is one), and its marker stands on it, its tip on the
    /// very place. Exploration Mode has neither.
    fn map_waypoint(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
    ) {
        use crate::ui::waypoint as wp;
        let k = p.scale;
        let mouse = ctx.input.mouse;
        let on_list = self.map_on_lists(area, k, mouse);
        let on_offer = self
            .map_view
            .offer_button
            .is_some_and(|r| r.contains(mouse.0, mouse.1));
        self.map_view.waypoint_mark = None;
        let settable = !self.admin.map_armed && state.explore.is_none();
        if settable && !on_list && !on_offer && ctx.input.double_clicked(&area) {
            let (x, y) = self.map_view.on_picture(area, mouse);
            let picked = match self.map_view.pointed {
                Some(at) => Some((at, self.map_view.pointed_name.clone())),
                None => map_place(x, y).map(|at| (at, None)),
            };
            if let Some(((ns, ew), name)) = picked {
                self.waypoints.set(wp::Waypoint { ns, ew, name });
            }
            // The double click neither pans nor offers Create Waypoint.
            self.map_view.offer = None;
            self.map_view.offer_button = None;
            self.map_view.press = None;
            self.map_view.drag = None;
        }
        let Some(w) = self.waypoints.active.clone() else {
            return;
        };
        let view = &self.map_view;
        let (px, py) = view.on_screen(area, map_pixel(w.ns, w.ew));
        if !area.contains(px, py) {
            return;
        }
        let Some(arrow) = p.art.cached(wp::ARROW_KEY, || Some(wp::arrow_image())) else {
            return;
        };
        let side = WAYPOINT_UNITS * k;
        let dst = Rect::new(
            px - side / 2.0,
            py - side * (1.0 - wp::ARROW_TIP),
            side,
            side,
        );
        p.list.push_clip(area);
        p.sprite_turned(&arrow, dst, WHITE, std::f32::consts::PI);
        p.list.pop_clip();
        self.map_view.waypoint_mark = Some(dst);
        if ctx.over(&dst) {
            let mut lines = vec![wp::set_text(&w)];
            if let Some(here) = state.here {
                lines.push(format!("{} away.", wp::distance_text(w.way_from(here).1)));
            }
            lines.push(MENU_TIP.to_owned());
            self.map_view.waypoint_tip = Some(("Waypoint".to_owned(), lines));
        }
    }

    /// The wheel over the picture zooms about the pointer, and a drag begun on it pans, unless a
    /// teleport is waiting for that press. The pan follows `pointer`, where it really is.
    fn map_pointer(&mut self, ctx: &mut Ctx<'_>, area: Rect, k: f32, pointer: (f32, f32)) {
        let armed = self.admin.map_armed;
        let mouse = ctx.input.mouse;
        let on_list = self.map_on_lists(area, k, mouse);
        let view = &mut self.map_view;
        let over = ctx.input.hover(&area) && !on_list;
        if over && ctx.input.wheel != 0.0 {
            let zoom = view.zoom * pyreal_primitives::num::math::powf(WHEEL_STEP, ctx.input.wheel);
            let anchor = view.on_picture(area, mouse);
            view.zoom_about(area, zoom, anchor);
            ctx.input.wheel = 0.0;
        }
        if let Some(last) = view.drag {
            if ctx.input.down[0] {
                // A pointer gone from the window holds the map where it is.
                if pointer.0.abs().max(pointer.1.abs()) < NOWHERE {
                    let k = view.shown().w / area.w;
                    view.centre.0 += (last.0 - pointer.0) * k;
                    view.centre.1 += (last.1 - pointer.1) * k;
                    view.settle(area);
                    view.drag = Some(pointer);
                }
            } else {
                view.drag = None;
            }
        } else if over
            && !armed
            && ctx.input.pressed[0]
            && !view
                .offer_button
                .is_some_and(|r| r.contains(mouse.0, mouse.1))
        {
            view.drag = Some(mouse);
            view.press = Some(mouse);
        }
    }

    /// The part of the picture the view shows, the sea's colour until the picture of the whole is
    /// drawn. Zoomed in past what the picture of the whole holds it is drawn from the tiles, one
    /// newly drawn a frame, the picture of the whole under any not drawn yet.
    fn draw_map(&mut self, p: &mut Painter<'_>, ctx: &Ctx<'_>, area: Rect) {
        let shown = self.map_view.shown();
        self.map_view.draw_part(p, ctx.time, area, shown);
    }

    /// The world's places ([`drawn_places`]): its own when its server published them, over those
    /// built in for its era; read once, and again when either changes.
    pub(crate) fn world_places(&mut self, art: &Art, state: &GameState) -> Arc<Vec<Place>> {
        let store = art.ac_data();
        let from: PlacesFrom = (
            state.era_id,
            state
                .map_places
                .as_ref()
                .map(|t| Arc::as_ptr(t).cast::<u8>() as usize),
            store.is_some(),
        );
        match &self.map_view.places {
            Some((was, places)) if *was == from => Arc::clone(places),
            _ => {
                let built_in = art
                    .file(places_file(state.era_id))
                    .map(read_places)
                    .unwrap_or_default();
                let below = |cell: u32| store.as_deref().and_then(|s| cell_underground(s, cell));
                let read = drawn_places_in(state.map_places.as_deref(), built_in, &below);
                let read = Arc::new(read);
                self.map_view.places = Some((from, Arc::clone(&read)));
                read
            }
        }
    }

    /// The places over the picture: the major towns' icons and names, then the houses', the era
    /// map's landmarks' and the places found's marks as the zoom shows them, and for an
    /// administrator every other place's too, with the landmarks' names and the portals' where
    /// they fit; and the name and place of the one under the pointer.
    fn map_places(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
    ) {
        let places = self.world_places(p.art, state);
        let view = &self.map_view;
        let k = p.scale;
        let town =
            TextStyle::new(Family::Heading, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let small = TextStyle::new(Family::Body, 11.0, ctx.colours.text()).edge(ctx.colours.edge());
        let mut taken: Vec<Rect> = Vec::new();
        let mut pointed_at: Option<&Place> = None;
        p.list.push_clip(area);
        // The towns first, so their names have the room.
        let icons =
            TownStyle::ALL.map(|style| p.art.cached(style.key(), || Some(town_icon(style))));
        let full = TOWN_UNITS * k;
        for place in places.iter().filter(|pl| pl.kind == PlaceKind::Town) {
            let at = view.on_screen(area, map_pixel(place.ns, place.ew));
            if !area.contains(at.0, at.1) {
                continue;
            }
            let style = TownStyle::of(&place.name);
            let side = full * style.size();
            let r = Rect::new(at.0 - side / 2.0, at.1 - side / 2.0, side, side);
            let index = TownStyle::ALL.iter().position(|&s| s == style).unwrap_or(0);
            match &icons[index] {
                Some(icon) => p.sprite(icon, r, WHITE),
                None => p.fill(r, PlaceKind::Town.colour()),
            }
            if ctx.over(&r) {
                pointed_at = Some(place);
            }
            taken.push(r);
            let (w, h) = (p.measure(&town, &place.name), p.line_height(&town));
            let left = self.map_view.town_name_x(area, at.0, w);
            let name = Rect::new(left, r.bottom(), w, h);
            if !taken.iter().any(|t| t.intersect(&name).is_some()) {
                p.text(&town, name.x, name.y, &place.name);
                taken.push(name);
            }
        }
        {
            let mouse = ctx.input.mouse;
            let pointed = pointed_at.is_none() && ctx.input.hover(&area);
            let mark_side = MARK_SIDE * k;
            let mut nearest: Option<(f32, &Place)> = None;
            // A player sees the era map's landmarks and the places they have found too.
            let found = (!state.is_admin).then(|| self.discovery.found(&places));
            let shown = |i: usize, place: &Place| {
                let kind = place.kind;
                kind != PlaceKind::Town
                    && (state.is_admin
                        || kind.players_see()
                        || place.on_era_map
                        || found.is_some_and(|f| f.get(i).copied().unwrap_or(false)))
                    && view.zoom >= kind.marked_from()
            };
            for (_, place) in places.iter().enumerate().filter(|(i, pl)| shown(*i, pl)) {
                let at = view.on_screen(area, map_pixel(place.ns, place.ew));
                if !area.contains(at.0, at.1) {
                    continue;
                }
                let mark = Rect::new(
                    at.0 - mark_side / 2.0,
                    at.1 - mark_side / 2.0,
                    mark_side,
                    mark_side,
                );
                p.fill(mark, 0xFF10_1010);
                p.fill(
                    Rect::new(
                        mark.x + k,
                        mark.y + k,
                        mark_side - 2.0 * k,
                        mark_side - 2.0 * k,
                    ),
                    place.kind.colour(),
                );
                if pointed {
                    let d = hypotf(mouse.0 - at.0, mouse.1 - at.1);
                    if d <= MARK_REACH * k && nearest.is_none_or(|(best, _)| d < best) {
                        nearest = Some((d, place));
                    }
                }
                if place.kind.named_at(view.zoom) {
                    let (w, h) = (p.measure(&small, &place.name), p.line_height(&small));
                    let r = Rect::new(
                        view.name_x(area, at.0, (mark_side, w)),
                        at.1 - h / 2.0,
                        w,
                        h,
                    );
                    if !taken.iter().any(|t| t.intersect(&r).is_some()) {
                        p.text(&small, r.x, r.y, &place.name);
                        taken.push(r);
                    }
                }
            }
            pointed_at = pointed_at.or(nearest.map(|(_, place)| place));
        }
        p.list.pop_clip();
        self.map_view.pointed = pointed_at.map(|pl| (pl.ns, pl.ew));
        self.map_view.pointed_name = pointed_at.map(|pl| pl.name.clone());
        if let Some(place) = pointed_at {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: a coordinate within the world.
            let at = coords_text(place.ns as f32, place.ew as f32);
            let lines = place
                .detail
                .iter()
                .flat_map(|d| d.lines().map(str::to_owned))
                .chain([at])
                .collect();
            self.tip = Some((place.name.clone(), lines));
        }
    }

    /// Where the player is, when that is in view: the radar's arrow tinted green in a white edge,
    /// for everyone, its middle on the very place and turned to `heading`, in degrees from north.
    fn map_player(&mut self, p: &mut Painter<'_>, area: Rect, at: (f32, f32), heading: f32) {
        self.map_view.you_mark = None;
        let (x, y) = map_pixel(f64::from(at.0), f64::from(at.1));
        if !self.map_view.shown().contains(x, y) {
            return;
        }
        let (px, py) = self.map_view.on_screen(area, (x, y));
        let tall = YOU_UNITS * p.scale;
        let piece = p.piece("minimap.arrow");
        let edged = piece.and_then(|piece| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let key = format!("{YOU_KEY}.{}", piece.src.h as u32);
            let art = p.art;
            let made = art.cached(&key, || you_image(&*art.image(piece.tex)?, piece.src));
            Some((piece, made?))
        });
        if let Some((piece, arrow)) = edged {
            // Its tip at the top, which is north; the edge's margin round it.
            let k = tall / piece.src.h.max(1.0);
            let (w, h) = (arrow.src.w * k, arrow.src.h * k);
            let dst = Rect::new(px - w / 2.0, py - h / 2.0, w, h);
            p.sprite_turned(&arrow, dst, WHITE, heading.to_radians());
            self.map_view.you_mark = Some(dst);
        } else if let Some(arrow) = p.art.cached(YOU_KEY, || Some(arrow_image(YOU_FILL))) {
            // The drawn one points down.
            let dst = Rect::new(px - tall / 2.0, py - tall / 2.0, tall, tall);
            let turn = (heading + 180.0).to_radians();
            p.sprite_turned(&arrow, dst, WHITE, turn);
            self.map_view.you_mark = Some(dst);
        }
    }

    /// A press on the map's picture `area` told to the plugins: the place under the pointer, the
    /// button and the modifiers held (the pad's A at the map's cursor is a left press there). The
    /// press is left to the map, which does nothing else with it but pan; one on the picture's
    /// margin, beyond the world, is told to no one.
    fn tell_map_presses(&mut self, ctx: &mut Ctx<'_>, area: Rect, k: f32) {
        let input = &*ctx.input;
        let mouse = input.mouse;
        let on_offer = self
            .map_view
            .offer_button
            .is_some_and(|r| r.contains(mouse.0, mouse.1));
        if !input.hover(&area) || on_offer || self.map_on_lists(area, k, mouse) {
            return;
        }
        let (x, y) = self.map_view.on_picture(area, input.mouse);
        let Some((ns, ew)) = map_place(x, y) else {
            return;
        };
        for (pressed, button) in
            input
                .pressed
                .iter()
                .zip([MapButton::Left, MapButton::Right, MapButton::Middle])
        {
            if *pressed {
                self.plugins
                    .push_input(pyreal_plugin_ui::Input::Map(MapClick {
                        ns,
                        ew,
                        button,
                        ctrl: input.ctrl,
                        shift: input.shift,
                        alt: input.alt,
                    }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place and its pixel are each other's, and Holtburg's is where the picture draws it.
    #[test]
    fn a_place_and_its_pixel_are_each_other_s_and_holtburg_is_where_the_picture_draws_it() {
        let (x, y) = map_pixel(42.2, 33.8);
        assert!((x - 4074.0).abs() < 0.01 && (y - 1797.0).abs() < 0.01);
        let (ns, ew) = map_place(x, y).expect("on the landscape");
        assert!((ns - 42.2).abs() < 1e-3 && (ew - 33.8).abs() < 1e-3);
        assert_eq!(map_place(5.0, 5.0).map(|_| ()), Some(()));
        assert_eq!(
            map_place(0.0, 3000.0),
            None,
            "the picture's edge, off the world"
        );
    }

    /// However a line of the grid falls on the pixels it darkens them as much in all.
    #[test]
    fn a_grid_line_is_as_strong_wherever_it_falls() {
        for thick in [0.05, 0.3, 1.0, 2.6] {
            for at in [10.0, 10.25, 10.5, 10.9] {
                let parts: Vec<_> = line_pixels(at, thick).collect();
                let ink: f32 = parts
                    .iter()
                    .map(|(_, n, a)| n * f32::from(*a) / 255.0)
                    .sum();
                assert!((ink - thick).abs() < 0.01, "{at} {thick}: {parts:?}");
                assert!(parts
                    .iter()
                    .all(|(x, n, _)| x.fract() == 0.0 && n.fract() == 0.0));
            }
        }
    }

    #[test]
    fn a_zoom_keeps_its_anchor_where_it_is_and_the_view_stays_on_the_picture() {
        let area = Rect::new(100.0, 50.0, 500.0, 500.0);
        let mut view = MapView::default();
        let anchor = (4074.0, 1797.0);
        let was = view.on_screen(area, anchor);
        view.zoom_about(area, 4.0, anchor);
        let now = view.on_screen(area, anchor);
        assert!(
            (was.0 - now.0).abs() < 0.1 && (was.1 - now.1).abs() < 0.1,
            "{was:?} {now:?}"
        );
        // At a corner the sea's edge holds the view rather than the anchor.
        view.zoom_about(area, LEAST_ZOOM, anchor);
        view.zoom_about(area, 4.0, (-SEA, -SEA));
        let shown = view.shown();
        assert!((shown.x + SEA).abs() < 1.0 && (shown.y + SEA).abs() < 1.0);
        view.zoom_about(area, 1e6, (0.0, 0.0));
        assert!(
            (view.zoom - most_zoom(area)).abs() < 1e-3,
            "held at the most"
        );
    }

    /// A view wider than tall shows the whole picture down its height at the fit, and all the sea
    /// round it zoomed out as far as it goes, the picture then in its middle; zoomed in, it is held
    /// on the map.
    #[test]
    fn a_wide_view_shows_the_whole_picture_down_its_height_and_stays_on_it() {
        let area = Rect::new(0.0, 0.0, 800.0, 500.0);
        let mut view = MapView {
            centre: (10.0, 10.0),
            ..MapView::default()
        };
        view.settle(area);
        assert!((view.shown().h - MAP_SIZE).abs() < 0.01);
        view.zoom_about(area, 0.1, (0.0, 0.0));
        let shown = view.shown();
        assert!((shown.h - WHOLE).abs() < 0.01, "{shown:?}");
        assert!(
            (shown.w / shown.h - 800.0 / 500.0).abs() < 1e-4,
            "shaped as the view"
        );
        assert_eq!(
            view.centre,
            (MAP_SIZE / 2.0, MAP_SIZE / 2.0),
            "the picture in the middle"
        );
        view.zoom_about(area, 4.0, (0.0, 0.0));
        let shown = view.shown();
        assert!(shown.x >= -SEA - 1.0 && shown.y >= -SEA - 1.0, "{shown:?}");
        assert!(shown.right() <= MAP_SIZE + SEA && shown.bottom() <= MAP_SIZE + SEA);
        let k = area.w / shown.w;
        assert!((area.h / shown.h - k).abs() < 1e-4, "one scale both ways");
    }

    /// The grid's lines stand at whole steps as far apart as the zoom keeps readable, and the
    /// edges write them as the game writes coordinates.
    #[test]
    fn the_grid_steps_with_the_zoom_and_names_its_lines_as_coordinates() {
        let area = Rect::new(0.0, 0.0, 600.0, 600.0);
        let mut view = MapView::default();
        view.settle(area);
        let (ew, ns) = grid(&view, area, 1.0);
        let step = |lines: &[(f64, f32)]| lines[1].0 - lines[0].0;
        assert_eq!(step(&ew), 50.0, "the whole world: every 50");
        assert_eq!(step(&ns), 50.0);
        assert!(ew.windows(2).all(|w| w[1].1 - w[0].1 >= GRID_MIN));
        view.zoom_about(area, 6.0, map_pixel(42.0, 33.0));
        let (ew, _) = grid(&view, area, 1.0);
        assert_eq!(step(&ew), 5.0, "closer: every 5");
        for (e, x) in &ew {
            let back = view.on_screen(area, map_pixel(0.0, *e)).0;
            assert!((back - x).abs() < 0.01);
            assert_eq!(e % 5.0, 0.0);
        }
        assert_eq!(grid_text(40.0, "N", "S"), "40N");
        assert_eq!(grid_text(-35.0, "E", "W"), "35W");
        assert_eq!(grid_text(0.0, "N", "S"), "0");
        assert_eq!(grid_text(2.5, "E", "W"), "2.5E");
    }

    /// The tiles under the view cover it exactly, as far past the picture's edges as they are
    /// drawn, and a view of the whole is every tile.
    #[test]
    fn the_tiles_under_a_view_cover_it() {
        let mut view = MapView::default();
        assert_eq!(view.tiles_shown(1).len(), 12 * 12);
        view.zoom = LEAST_ZOOM;
        assert_eq!(
            view.tiles_shown(1).len(),
            14 * 14,
            "and the sea by the coasts"
        );
        for (times, zoom) in [(1, 14.0), (FINE, 42.0)] {
            view.zoom = zoom;
            for centre in [(1024.0, 1024.0), (0.0, 1024.0)] {
                view.centre = centre;
                let parts = view.tiles_shown(times);
                assert_eq!(parts.len(), 4, "the view stands on a corner of four tiles");
                let area: f32 = parts.iter().map(|(_, r)| r.w * r.h).sum();
                let shown = view.shown();
                let drawn = past_edges(PAST).intersect(&shown).expect("in view");
                assert!((area - drawn.w * drawn.h).abs() < 1.0);
            }
        }
    }

    /// The places built in for each era read and each stands on the landscape: the end of
    /// retail's have every kind, and Launch's no houses.
    #[test]
    fn the_built_in_places_read_and_each_stands_on_the_landscape() {
        use pyreal_primitives::EraId;
        let pieces = crate::pieces::Pieces::built_in();
        let read = |era: EraId| read_places(pieces.get(places_file(era)).expect("built in"));
        for era in EraId::ALL {
            let places = read(era);
            assert!(places.iter().any(|p| p.kind == PlaceKind::Town), "{era:?}");
            for place in &places {
                let (x, y) = map_pixel(place.ns, place.ew);
                assert!(map_place(x, y).is_some(), "{place:?}");
            }
        }
        let eor = read(EraId::Eor);
        for kind in PlaceKind::ALL {
            assert!(eor.iter().any(|p| p.kind == kind), "{kind:?}");
        }
        assert!(!read(EraId::Launch)
            .iter()
            .any(|p| p.kind == PlaceKind::Cottage));
        assert!(read_places(b"<html>").is_empty());
        // Players see the towns and houses; every other kind is an administrator's.
        let players: Vec<PlaceKind> = PlaceKind::ALL
            .into_iter()
            .filter(|k| k.players_see())
            .collect();
        assert_eq!(
            players,
            [
                PlaceKind::Town,
                PlaceKind::Cottage,
                PlaceKind::Villa,
                PlaceKind::Mansion
            ]
        );
    }

    fn spot_of(cell: u32, x: f32, y: f32) -> (f64, f64) {
        use pyreal_primitives::{CellId, Frame, Quat, Vec3};
        spot(&Position::new(
            CellId(cell),
            Frame::new(Vec3::new(x, y, 0.0), Quat::IDENTITY),
        ))
    }

    fn place(kind: PlaceKind, name: &str, (ns, ew): (f64, f64), detail: Option<&str>) -> Place {
        Place {
            kind,
            name: name.to_owned(),
            ns,
            ew,
            detail: detail.map(str::to_owned),
            on_era_map: false,
            at: None,
            to: None,
        }
    }

    /// A world that publishes its map marks (version 2 of its places) has them drawn in place of
    /// the built-in places, each with its detail, and a mark of a kind this client does not know
    /// left out.
    #[test]
    fn a_world_s_marks_are_drawn_alone_with_their_detail_and_unknown_kinds_left_out() {
        let served = "dereth-places-store\t2\nworld\tW\n\
            place\tvendor\tpublished\t1\tShopkeep\t0xA9B40021 82.000 6.000 94.000\t0\t0\t-\t-\n\
            mark\tdungeon\tDrudge Hideout\t0xA9B40021 84.000 7.500 0.000\tFor levels 5 and up.\\nHolds a vendor.\n\
            mark\tfountain\tWishing Well\t0xA9B40021 84.000 7.500 0.000\t-\n";
        let built_in = vec![place(PlaceKind::Cottage, "Cottage", (1.0, 1.0), None)];
        let places = drawn_places(Some(served), built_in.clone());
        assert_eq!(places.len(), 1, "{places:?}");
        assert_eq!(places[0].kind, PlaceKind::Dungeon);
        assert_eq!(
            places[0].detail.as_deref(),
            Some("For levels 5 and up.\nHolds a vendor.")
        );
        let (ns, ew) = spot_of(0xA9B4_0021, 84.0, 7.5);
        assert!((places[0].ns - ns).abs() < 1e-9 && (places[0].ew - ew).abs() < 1e-9);
        assert_eq!(drawn_places(None, built_in.clone()), built_in);
        assert_eq!(
            drawn_places(Some("{\"places\":[]}"), built_in.clone()),
            built_in
        );
        assert_eq!(
            drawn_places(Some("dereth-places-store\t1\nworld\tW\n"), built_in.clone()),
            built_in,
            "a world with nothing placed"
        );
    }

    /// The towns built in for `era` are `want`, each within a few hundred metres of its spot, and
    /// each of `landmarks` is a landmark.
    fn assert_towns(era: pyreal_primitives::EraId, want: &[(&str, f64, f64)], landmarks: &[&str]) {
        let pieces = crate::pieces::Pieces::built_in();
        let places = read_places(pieces.get(places_file(era)).expect("built in"));
        let towns: Vec<&Place> = places
            .iter()
            .filter(|p| p.kind == PlaceKind::Town)
            .collect();
        let names: Vec<&str> = towns.iter().map(|p| p.name.as_str()).collect();
        let wanted: Vec<&str> = want.iter().map(|t| t.0).collect();
        assert_eq!(names, wanted, "{era:?}");
        for (town, (name, ns, ew)) in towns.iter().zip(want) {
            assert!(hypot(town.ns - ns, town.ew - ew) < 0.6, "{name}: {town:?}");
        }
        for name in landmarks {
            assert!(
                places
                    .iter()
                    .any(|p| p.kind == PlaceKind::Landmark && p.name == *name),
                "{era:?} {name}"
            );
        }
    }

    /// The end of retail's built-in towns are the towns and settlements its in-game map drew,
    /// the far north's among them; the places it marked only with a cross are landmarks.
    #[test]
    fn the_end_of_retail_s_towns_are_those_its_map_drew_where_each_stands() {
        const TOWNS: [(&str, f64, f64); 50] = [
            ("Ahurenga", 47.1, -90.3),
            ("Al-Arqas", -31.2, 13.7),
            ("Al-Jalima", 7.4, 4.8),
            ("Arwic", 33.2, 56.6),
            ("Ayan Baqur", -60.0, -88.0),
            ("Baishi", -49.5, 62.5),
            ("Bandit Castle", 66.4, 49.9),
            ("Bluespire", 39.4, -75.4),
            ("Candeth Keep", -87.5, -67.2),
            ("Cragstone", 25.7, 49.2),
            ("Crater Lake Village", 64.8, 13.5),
            ("Danby's Outpost", 23.4, -28.7),
            ("Dryreach", -8.1, 73.0),
            ("Eastham", 17.6, 63.3),
            ("Fiun Outpost", 95.9, -56.8),
            ("Fort Tethana", 1.5, -71.8),
            ("Glenden Wood", 29.6, 27.2),
            ("Greenspire", 43.2, -66.8),
            ("Hebian-to", -39.1, 83.2),
            ("Holtburg", 42.3, 33.7),
            ("Kara", -83.3, 47.1),
            ("Khayyaban", -47.6, 24.7),
            ("Kryst", -74.6, 84.5),
            ("Lin", -54.5, 73.1),
            ("Linvak Tukal", -77.6, 28.0),
            ("Lytelthorpe", 0.9, 51.1),
            ("MacNiall's Freehold", -74.2, 92.3),
            ("Mayoi", -61.6, 81.9),
            ("Nanto", -52.5, 82.1),
            ("Neydisa Castle", 69.6, 17.6),
            ("Oolutanga's Refuge", 2.3, 95.5),
            ("Plateau Village", 44.2, -43.4),
            ("Qalaba'r", -74.4, 19.3),
            ("Redspire", 40.6, -83.0),
            ("Rithwic", 10.8, 58.7),
            ("Samsur", -2.8, 19.4),
            ("Sanamar", 71.9, -61.1),
            ("Sawato", -28.7, 59.3),
            ("Shoushi", -33.5, 72.8),
            ("Silyun", 87.3, -70.5),
            ("Stonehold", 68.8, -21.6),
            ("Timaru", 44.2, -78.0),
            ("Tou-Tou", -28.2, 95.8),
            ("Tufa", -14.0, 5.3),
            ("Uziz", -25.2, 28.3),
            ("Wai Jhou", -61.9, -51.4),
            ("Xarabydun", -41.8, 16.0),
            ("Yanshi", -12.1, 42.4),
            ("Yaraq", -21.6, -1.7),
            ("Zaikhal", 13.7, 0.6),
        ];
        assert_towns(
            pyreal_primitives::EraId::Eor,
            &TOWNS,
            &["Beach Fort", "Eastwatch", "Westwatch", "Merwart Village"],
        );
    }

    /// End of Retail's towns wear the glyphs its map drew: the heritages' towns theirs, and the
    /// 17 others the settlement's.
    #[test]
    fn each_town_wears_the_glyph_the_end_of_retail_s_map_drew() {
        let pieces = crate::pieces::Pieces::built_in();
        let eor = read_places(
            pieces
                .get(places_file(pyreal_primitives::EraId::Eor))
                .expect("built in"),
        );
        let towns: Vec<&str> = eor
            .iter()
            .filter(|p| p.kind == PlaceKind::Town)
            .map(|p| p.name.as_str())
            .collect();
        for (name, _) in TOWN_STYLES {
            assert!(towns.contains(&name), "{name}");
        }
        let count = |style: TownStyle| towns.iter().filter(|n| TownStyle::of(n) == style).count();
        assert_eq!(
            TownStyle::ALL.map(count),
            [9, 11, 13, 17],
            "Aluvian, Gharu'ndim, Sho and settlements"
        );
        assert_eq!(TownStyle::of("hebian-To"), TownStyle::Sho);
        assert_eq!(TownStyle::of("Northern Point"), TownStyle::Settlement);
    }

    /// February 2005's built-in towns are the 47 its in-game map drew, before the north's
    /// Viamontian towns came; Beach Fort, which it marked with a cross, is a landmark.
    #[test]
    fn february_2005_s_towns_are_those_its_map_drew_where_each_stood() {
        const TOWNS: [(&str, f64, f64); 47] = [
            ("Ahurenga", 47.1, -90.3),
            ("Al-Arqas", -31.2, 13.9),
            ("Al-Jalima", 7.4, 4.8),
            ("Arwic", 33.5, 56.8),
            ("Ayan Baqur", -59.8, -87.9),
            ("Baishi", -49.4, 62.5),
            ("Bandit Castle", 66.4, 49.9),
            ("Bluespire", 39.4, -75.4),
            ("Candeth Keep", -87.5, -67.2),
            ("Cragstone", 25.6, 49.2),
            ("Crater Lake Village", 64.8, 13.5),
            ("Danby's Outpost", 23.4, -28.7),
            ("Dryreach", -7.9, 73.0),
            ("Eastham", 17.7, 63.4),
            ("Fort Tethana", 1.5, -71.8),
            ("Glenden Wood", 29.7, 27.5),
            ("Greenspire", 43.2, -66.8),
            ("Hebian-to", -39.2, 83.1),
            ("Holtburg", 42.3, 33.3),
            ("Kara", -83.3, 47.1),
            ("Khayyaban", -47.6, 24.7),
            ("Kryst", -74.3, 84.4),
            ("Lin", -54.5, 73.2),
            ("Linvak Tukal", -77.6, 28.0),
            ("Lytelthorpe", 0.7, 51.4),
            ("MacNiall's Freehold", -74.0, 92.2),
            ("Mayoi", -61.8, 82.1),
            ("Nanto", -52.7, 82.3),
            ("Neydisa Castle", 69.6, 17.6),
            ("Oolutanga's Refuge", 2.3, 95.5),
            ("Plateau Village", 44.2, -43.4),
            ("Qalaba'r", -74.3, 19.2),
            ("Redspire", 40.6, -83.0),
            ("Rithwic", 10.5, 58.3),
            ("Samsur", -2.9, 19.4),
            ("Sawato", -28.7, 59.4),
            ("Shoushi", -33.6, 72.7),
            ("Stonehold", 68.8, -21.6),
            ("Timaru", 44.2, -78.0),
            ("Tou-Tou", -28.0, 95.9),
            ("Tufa", -14.0, 5.3),
            ("Uziz", -25.1, 28.2),
            ("Wai Jhou", -62.1, -51.3),
            ("Xarabydun", -41.9, 15.8),
            ("Yanshi", -12.4, 44.3),
            ("Yaraq", -21.5, -1.5),
            ("Zaikhal", 13.6, 0.6),
        ];
        assert_towns(
            pyreal_primitives::EraId::Infiltration,
            &TOWNS,
            &["Beach Fort"],
        );
    }

    /// The launch's built-in towns are the 26 its in-game map of 1999 drew, Yanshi and Tou-Tou
    /// where they stood then; the places it marked only with a dot or a cross are landmarks.
    #[test]
    fn the_launch_s_towns_are_those_its_map_drew_where_each_stood() {
        const TOWNS: [(&str, f64, f64); 26] = [
            ("Al-Arqas", -31.2, 13.9),
            ("Al-Jalima", 7.4, 4.8),
            ("Arwic", 33.5, 56.8),
            ("Baishi", -49.4, 62.5),
            ("Cragstone", 25.6, 49.2),
            ("Dryreach", -7.9, 73.0),
            ("Eastham", 17.7, 63.4),
            ("Glenden Wood", 29.7, 27.5),
            ("Hebian-to", -39.2, 83.1),
            ("Holtburg", 42.3, 33.3),
            ("Khayyaban", -47.6, 24.7),
            ("Lin", -54.5, 73.2),
            ("Lytelthorpe", 0.7, 51.4),
            ("Mayoi", -61.8, 82.1),
            ("Nanto", -52.7, 82.3),
            ("Qalaba'r", -74.3, 19.2),
            ("Rithwic", 10.5, 58.3),
            ("Samsur", -2.9, 19.4),
            ("Sawato", -28.7, 59.4),
            ("Shoushi", -33.6, 72.7),
            ("Tou-Tou", -28.2, 95.8),
            ("Tufa", -14.0, 5.3),
            ("Uziz", -25.1, 28.2),
            ("Yanshi", -12.7, 46.3),
            ("Yaraq", -21.5, -1.5),
            ("Zaikhal", 13.6, 0.6),
        ];
        assert_towns(
            pyreal_primitives::EraId::Launch,
            &TOWNS,
            &[
                "Kara",
                "Fort Tethana",
                "Plateau Village",
                "Stonehold",
                "Crater Lake Village",
                "Beach Fort",
            ],
        );
    }

    /// A player starts with the towns and the points of interest each era's own map drew: its
    /// built-in landmarks, which are exactly those, and nothing more but houses. A landmark left
    /// off the era's map is gone from its list.
    #[test]
    fn a_player_starts_with_the_towns_and_points_of_interest_their_era_s_map_drew() {
        use pyreal_primitives::EraId;
        let pieces = crate::pieces::Pieces::built_in();
        // Each era: its towns and landmarks, some landmarks it has, and some it has not.
        type Start = (
            EraId,
            usize,
            usize,
            &'static [&'static str],
            &'static [&'static str],
        );
        let eras: [Start; 3] = [
            (
                EraId::Launch,
                26,
                62,
                &[
                    "Colier Mine",
                    "Empyrean Stone Head",
                    "Crater Lake Village",
                    "Kara",
                ],
                &["Danby's Outpost", "Underground City"],
            ),
            (
                EraId::Infiltration,
                47,
                62,
                &[
                    "Mite Maze",
                    "Black Hill",
                    "Undead Village",
                    "Aerlinthe Island",
                ],
                &[
                    "Relic Town",
                    "Tenkarrdun",
                    "Caulcano",
                    "East Fork Dam",
                    "Mar'uun",
                ],
            ),
            (
                EraId::Eor,
                50,
                74,
                &[
                    "Relic Town",
                    "Caulcano",
                    "Freebooter Keep",
                    "Moarsman Spawning Pools",
                ],
                &["Mar'uun", "Underground City", "Fenmalain Vestibule"],
            ),
        ];
        for (era, towns, landmarks, some, none) in eras {
            let places = Arc::new(read_places(pieces.get(places_file(era)).expect("built in")));
            let count = |kind| places.iter().filter(|p| p.kind == kind).count();
            assert_eq!(count(PlaceKind::Town), towns, "{era:?}");
            assert_eq!(count(PlaceKind::Landmark), landmarks, "{era:?}");
            for name in some {
                assert!(
                    places
                        .iter()
                        .any(|p| p.kind == PlaceKind::Landmark && p.name == *name),
                    "{era:?} {name}"
                );
            }
            for name in none {
                assert!(
                    !places
                        .iter()
                        .any(|p| p.kind == PlaceKind::Landmark && p.name == *name),
                    "{era:?} {name}"
                );
            }
            let mut found = crate::ui::discovery::Discovery::default();
            let seen: Vec<&Place> = (0..places.len())
                .filter(|&i| found.player_sees(&places, i))
                .map(|i| &places[i])
                .collect();
            let houses = places.iter().filter(|p| p.kind.players_see()).count() - towns;
            assert_eq!(seen.len(), towns + landmarks + houses, "{era:?}");
            assert!(seen
                .iter()
                .all(|p| p.kind.players_see() || p.kind == PlaceKind::Landmark));
        }
    }

    /// A world's published towns are named as the era's built-in towns at their spots, a built-in
    /// town the world has no town at is added, and the world's other towns and marks stay; its
    /// landmark at a built-in one gives way to it, and the era map's landmarks are all there.
    #[test]
    fn a_world_s_towns_and_landmarks_give_way_to_the_built_in_ones_and_lack_none_of_them() {
        let served = "dereth-places-store\t2\nworld\tW\n\
            mark\ttown\tFiun\t0x38F7001B 91.200 52.800 0.000\t-\n\
            mark\ttown\tNorthern Point\t0x89F40003 12.000 64.800 0.000\t-\n\
            mark\tlandmark\tFreehold\t0xF224001A 81.600 33.600 0.000\t-\n\
            mark\tlandmark\tRetreat\t0x7ACA0011 62.000 14.000 0.000\t-\n";
        let on_map = |kind, name, at| Place {
            on_era_map: true,
            ..place(kind, name, at, None)
        };
        let built_in = vec![
            on_map(PlaceKind::Town, "Fiun Outpost", (95.9, -56.8)),
            on_map(PlaceKind::Town, "Sanamar", (71.9, -61.1)),
            on_map(PlaceKind::Landmark, "Mountain Retreat", (59.7, -4.1)),
        ];
        let places = drawn_places(Some(served), built_in);
        let named = |kind: PlaceKind| -> Vec<&str> {
            let mut v: Vec<&str> = places
                .iter()
                .filter(|p| p.kind == kind)
                .map(|p| p.name.as_str())
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(
            named(PlaceKind::Town),
            ["Fiun Outpost", "Northern Point", "Sanamar"]
        );
        // The world's landmark at the built-in one gives way to it; its others are found.
        assert_eq!(named(PlaceKind::Landmark), ["Freehold", "Mountain Retreat"]);
        let on_era_map: Vec<&str> = places
            .iter()
            .filter(|p| p.on_era_map)
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(on_era_map, ["Fiun Outpost", "Sanamar", "Mountain Retreat"]);
        let fiun = places.iter().find(|p| p.name == "Fiun Outpost").unwrap();
        let (ns, ew) = spot_of(0x38F7_001B, 91.2, 52.8);
        assert!(
            (fiun.ns - ns).abs() < 1e-9 && (fiun.ew - ew).abs() < 1e-9,
            "at the world's spot"
        );
    }

    /// With the data's word, a place in a dungeon's room is left out even where its landblock has
    /// land, and one in a building's room is kept; marks the same.
    #[test]
    fn the_data_tells_a_dungeon_s_rooms_from_a_building_s() {
        let served = "dereth-places-store\t1\nworld\tW\n\
            place\tportal\tpublished\t1\tHub Portal\t0x15680104 148.667 -0.658 -63.995\t0\t0\t-\t0xC09B0015 64.200 119.300 2.000\n\
            place\tvendor\tpublished\t2\tIn A Shop\t0x15680150 85.000 6.000 20.000\t0\t0\t-\t-\n\
            place\tnpc\tpublished\t3\tOut Front\t0x15680021 83.000 9.000 20.000\t0\t0\t-\t-\n";
        let below = |cell: u32| Some(cell == 0x1568_0104);
        let names = |places: &[Place]| {
            let mut v: Vec<String> = places.iter().map(|p| p.name.clone()).collect();
            v.sort();
            v
        };
        let places = drawn_places_in(Some(served), Vec::new(), &below);
        assert_eq!(names(&places), ["In A Shop", "Out Front"]);
        // Without the data the landblock's land keeps both rooms' places.
        let without = names(&drawn_places(Some(served), Vec::new()));
        assert!(without.iter().any(|n| n == "Hub Portal"), "{without:?}");
        let marked = "dereth-places-store\t2\nworld\tW\n\
            mark\tportal\tHub Portal\t0x15680104 148.667 -0.658 -63.995\t-\n\
            mark\tvendor\tIn A Shop\t0x15680150 85.000 6.000 20.000\t-\n";
        let places = drawn_places_in(Some(marked), Vec::new(), &below);
        assert_eq!(names(&places), ["In A Shop"]);
    }

    /// The End of Retail data: the portal hub under 0x1568 is a dungeon's room, a Holtburg shop a
    /// building's.
    #[test]
    #[ignore = "reads the End of Retail data: PYREAL_TEST_DAT_DIR"]
    fn the_data_says_which_rooms_are_underground() {
        let store = pyreal_dat::testing::open_store_or_fail();
        assert_eq!(cell_underground(&store, 0x1568_0104), Some(true));
        assert_eq!(cell_underground(&store, 0xA9B4_0150), Some(false));
        assert_eq!(cell_underground(&store, 0x1568_7FFF), None);
    }

    /// A world that publishes only its places (version 1) has its lifestones, vendors, people and
    /// portals drawn in place of the built-in ones: what stands in a dungeon is left out, a portal
    /// into a dungeon is its entrance and one across the land marks where it leads, and a built-in
    /// place at the same spot gives its kind and its detail. The other kinds stay built in.
    #[test]
    fn a_world_s_own_places_stand_for_the_built_in_ones_of_their_kinds() {
        let served = "dereth-places-store\t1\nworld\tW\n\
            place\tlifestone\tpublished\t509\tLife Stone\t0x01AC0118 60.000 -50.000 0.000\t0\t0\t-\t-\n\
            place\tvendor\tpublished\t1\tJonathan the Grocer\t0xA9B40021 82.000 6.000 94.000\t0\t0\t-\t-\n\
            place\tvendor\tpublished\t2\tIn A Shop\t0xA9B40150 85.000 6.000 94.000\t0\t0\t-\t-\n\
            place\tnpc\tpublished\t3\tIlsin\t0xA9B40021 83.000 9.000 94.000\t0\t0\t-\t-\n\
            place\tportal\tpublished\t4\tPortal to Drudge Hideout\t0xA9B40021 84.000 7.500 94.000\t0\t0\t-\t0x01AC0118 60.000 -50.000 0.000\n\
            place\tportal\tpublished\t5\tNew Hole\t0xA9B40021 90.000 7.500 94.000\t0\t0\t-\t0x01AD0100 60.000 -50.000 0.000\n\
            place\tportal\tpublished\t6\tArwic Portal\t0xA9B40021 86.000 8.000 94.000\t0\t0\t-\t0xC6A9000D 30.000 100.000 12.500\n";
        let built_in = vec![
            place(PlaceKind::Town, "Holtburg", (42.28, 33.31), None),
            place(PlaceKind::Vendor, "Gone", (0.0, 0.0), None),
            place(
                PlaceKind::Collector,
                "Ilsin the Collector",
                spot_of(0xA9B4_0021, 83.0, 9.0),
                None,
            ),
            place(
                PlaceKind::Dungeon,
                "Drudge Hideout",
                spot_of(0xA9B4_0021, 84.0, 7.5),
                Some("Holds a lifestone."),
            ),
        ];
        let places = drawn_places(Some(served), built_in);
        let named = |kind: PlaceKind| -> Vec<&str> {
            let mut v: Vec<&str> = places
                .iter()
                .filter(|p| p.kind == kind)
                .map(|p| p.name.as_str())
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(named(PlaceKind::Town), ["Holtburg"], "built in");
        assert_eq!(
            named(PlaceKind::Vendor),
            ["In A Shop", "Jonathan the Grocer"],
            "the world's, a shop in a building among them"
        );
        assert!(named(PlaceKind::Lifestone).is_empty(), "the dungeon's");
        assert_eq!(named(PlaceKind::Collector), ["Ilsin"]);
        assert!(named(PlaceKind::Npc).is_empty());
        assert_eq!(named(PlaceKind::Dungeon), ["Drudge Hideout", "New Hole"]);
        let hideout = places.iter().find(|p| p.name == "Drudge Hideout").unwrap();
        assert_eq!(hideout.detail.as_deref(), Some("Holds a lifestone."));
        assert_eq!(named(PlaceKind::Portal), ["Arwic Portal"]);
        let drop = places.iter().find(|p| p.kind == PlaceKind::Drop).unwrap();
        assert_eq!(drop.name, "Arwic Portal");
        let (ns, ew) = spot_of(0xC6A9_000D, 30.0, 100.0);
        assert!((drop.ns - ns).abs() < 1e-9 && (drop.ew - ew).abs() < 1e-9);
    }

    /// Over the game's data the map's world and picture of the whole are built ahead, off the
    /// frame, so the first open draws them at once; a close keeps them, and only other data has
    /// them built again, the old picture let go.
    #[test]
    #[cfg_attr(
        not(feature = "retail-dats"),
        ignore = "reads the retail dats: --features retail-dats"
    )]
    fn the_map_is_built_ahead_off_the_frame_and_opens_drawn() {
        use pyreal_dat::testing::{classic_shortfall, open_classic_store_or_fail, open_store};
        use std::time::Instant;
        let open = || {
            open_store()
                .or_else(|| {
                    classic_shortfall()
                        .is_none()
                        .then(open_classic_store_or_fail)
                })
                .expect("the retail dats, or the older ones")
        };
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let store = Arc::new(open());
        // What the first open waited for before: the build begun as the map opened.
        let t = Instant::now();
        MapBuild::start(Arc::clone(&store), true)
            .wait()
            .expect("the map builds");
        let on_open = ms(t);

        let art = Art::empty();
        art.set_ac_store(Arc::clone(&store));
        let mut view = MapView::default();
        let t = Instant::now();
        view.preload(&art);
        assert!(view.is_building(), "begun on the first frame in the world");
        let mut frames = 1;
        while !view.is_ready() {
            view.preload(&art);
            frames += 1;
            assert!(t.elapsed().as_secs() < 60, "built in time");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let ahead = ms(t);
        assert!(frames > 1, "built off the frame");
        assert!(
            art.lookup(OVERVIEW_KEY).is_none(),
            "the picture of the whole waits for the map to open"
        );

        let t = Instant::now();
        view.keep_picture(&art);
        let first_open = ms(t);
        assert!(
            art.lookup(OVERVIEW_KEY).flatten().is_some(),
            "drawn at once"
        );
        let whole = art.lookup(OVERVIEW_KEY).flatten().map(|s| s.tex);
        for _ in 0..3 {
            view.preload(&art);
            view.keep_picture(&art);
        }
        assert!(
            view.is_ready() && !view.is_building(),
            "kept, not built again"
        );
        assert_eq!(art.lookup(OVERVIEW_KEY).flatten().map(|s| s.tex), whole);
        eprintln!(
            "built as the map opened: {on_open:.0} ms; built ahead: {ahead:.0} ms over {frames} \
             frames; the first open after: {first_open:.2} ms"
        );

        art.set_ac_store(Arc::new(open()));
        view.preload(&art);
        assert!(view.is_building(), "other data, built again");
        assert!(art.lookup(OVERVIEW_KEY).is_none(), "the old picture let go");
    }
}
