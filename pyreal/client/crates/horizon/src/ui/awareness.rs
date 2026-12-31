//! The Maps and Awareness settings and what the radar draws with them: range rings, a shape for
//! each kind of marker, and the land under the radar: the world map about the player, and nothing
//! until that is built.
//!
//! Each feature asks the world's policy first ([`GameState::allows_feature`]), by the keys in
//! [`pyreal_plugin_api::CLIENT_FEATURES`].

use std::sync::Arc;

use crate::ui::waypoint::Units;
use pyreal_scene::world_map::WorldMap;

use crate::art::Image;
use crate::draw::{Argb, Rect, WHITE};
use crate::ui::game::{BlipKind, GameState};
use crate::ui::paint::Painter;

/// The world policy's keys for the radar's rings, its marker shapes and the land under it.
pub const RINGS_FEATURE: &str = "radar_rings";
pub const MARKERS_FEATURE: &str = "radar_styles";
pub const LAND_FEATURE: &str = "landscape_radar";
/// The world policy's key for the health bars over creatures, the debuffs on them and the
/// player's own bars.
pub const PLATES_FEATURE: &str = "nameplates";

/// The keys of Show Quest Markers on NPCs and Show Debuffs on All Monsters.
pub const QUEST_MARKERS_KEY: &str = "quest-markers";
pub const ALL_DEBUFFS_KEY: &str = "all-debuffs";
/// The keys of DreamWeave's Activity card, its World Event notices and their sound.
pub const ACTIVITY_CARD_KEY: &str = "activity-card";
pub const EVENT_NOTICES_KEY: &str = "world-event-notices";
pub const EVENT_SOUND_KEY: &str = "world-event-sound";
/// The key of Infinite Leaftide's Health of Nearby Creatures.
pub const NEARBY_HEALTH_KEY: &str = "nearby-health";

/// The settings file's keys, in the order the file writes them.
pub const KEYS: [&str; 28] = [
    "radar-rings",
    "radar-markers",
    "mini-map",
    "health-bars",
    "bar-debuffs",
    QUEST_MARKERS_KEY,
    ALL_DEBUFFS_KEY,
    "own-bars",
    MARKER_VISIBILITY_KEY,
    SHOWN[0].2,
    SHOWN[1].2,
    SHOWN[2].2,
    SHOWN[3].2,
    SHOWN[4].2,
    SHOWN[5].2,
    SHOWN[6].2,
    SHOWN[7].2,
    SHOWN[8].2,
    SHOWN[9].2,
    YOUR_CORPSE.1,
    JOURNAL_ENTRIES.1,
    STAIRS.1,
    YOUR_PETS.1,
    OTHER_PETS.1,
    ACTIVITY_CARD_KEY,
    EVENT_NOTICES_KEY,
    EVENT_SOUND_KEY,
    NEARBY_HEALTH_KEY,
];

/// Each kind of marker the radar can leave out: the mark, its box on the Interface page and its
/// key in the settings file, in the order of [`Mark`].
pub const SHOWN: [(Mark, &str, &str); 10] = [
    (Mark::Monster, "Monsters", "radar-show-monsters"),
    (Mark::Person, "People", "radar-show-people"),
    (Mark::Vendor, "Vendors", "radar-show-vendors"),
    (Mark::Player, "Players", "radar-show-players"),
    (Mark::Fellow, "Fellows", "radar-show-fellows"),
    (Mark::Portal, "Portals", "radar-show-portals"),
    (Mark::LifeStone, "Lifestones", "radar-show-life-stones"),
    (Mark::Corpse, "Creature Corpses", "radar-show-corpses"),
    (Mark::Door, "Doors", "radar-show-doors"),
    (Mark::Thing, "Other Things", "radar-show-things"),
];

/// The box for the player's own corpse on the Interface page and its key in the settings file.
pub const YOUR_CORPSE: (&str, &str) = ("Your Corpse", "radar-show-your-corpse");

/// The box for the dungeon maps' stairs and its key in the settings file.
pub const STAIRS: (&str, &str) = ("Stairs", "radar-show-stairs");

/// The boxes for the player's own Mule and summoned creatures and for other people's, whose
/// markers follow these and not Monsters or People, and their keys in the settings file.
pub const YOUR_PETS: (&str, &str) = ("Your Mule and Summons", "radar-show-your-pets");
pub const OTHER_PETS: (&str, &str) = ("Other Mules and Summons", "radar-show-other-pets");

/// Marker Visibility's own setting: every marker shown, or the boxes under it chosen one by one.
pub const MARKER_VISIBILITY_KEY: &str = "marker-visibility";

/// The box for the journal's pages with a place, on the map, and its key in the settings file.
pub const JOURNAL_ENTRIES: (&str, &str) = ("Journal Entries", "radar-show-journal-entries");

/// A box under Marker Visibility: a kind of marker by its place in [`SHOWN`], the player's own
/// corpse, the dungeon maps' stairs, the journal's pages on the map, or the Mules and summoned
/// creatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visible {
    Kind(usize),
    YourCorpse,
    Stairs,
    JournalEntries,
    YourPets,
    OtherPets,
}

/// What Marker Visibility shows: every marker, or those whose boxes are ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerVisibility {
    All,
    Custom,
}

impl Choice for MarkerVisibility {
    const ALL: &'static [Self] = &[Self::All, Self::Custom];
    fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Custom => "Custom",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Custom => "custom",
        }
    }
}

impl Visible {
    /// The boxes in order, the Mules and summons after the fellows, the player's corpse after the
    /// creatures', the stairs after the doors,
    /// the journal's pages before Other Things, which stays last.
    pub const ALL: [Self; 15] = [
        Self::Kind(0),
        Self::Kind(1),
        Self::Kind(2),
        Self::Kind(3),
        Self::Kind(4),
        Self::YourPets,
        Self::OtherPets,
        Self::Kind(5),
        Self::Kind(6),
        Self::Kind(7),
        Self::YourCorpse,
        Self::Kind(8),
        Self::Stairs,
        Self::JournalEntries,
        Self::Kind(9),
    ];

    #[must_use]
    pub const fn caption(self) -> &'static str {
        match self {
            Self::Kind(i) => SHOWN[i].1,
            Self::YourCorpse => YOUR_CORPSE.0,
            Self::Stairs => STAIRS.0,
            Self::JournalEntries => JOURNAL_ENTRIES.0,
            Self::YourPets => YOUR_PETS.0,
            Self::OtherPets => OTHER_PETS.0,
        }
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Kind(i) => SHOWN[i].2,
            Self::YourCorpse => YOUR_CORPSE.1,
            Self::Stairs => STAIRS.1,
            Self::JournalEntries => JOURNAL_ENTRIES.1,
            Self::YourPets => YOUR_PETS.1,
            Self::OtherPets => OTHER_PETS.1,
        }
    }

    /// Its bit in [`Settings::radar_hidden`].
    const fn bit(self) -> u16 {
        match self {
            Self::Kind(i) => 1 << i,
            Self::YourCorpse => 1 << SHOWN.len(),
            Self::JournalEntries => 1 << (SHOWN.len() + 1),
            Self::Stairs => 1 << (SHOWN.len() + 2),
            Self::YourPets => 1 << (SHOWN.len() + 3),
            Self::OtherPets => 1 << (SHOWN.len() + 4),
        }
    }

    /// The box keyed `key`.
    fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.key() == key)
    }
}

/// A choice of a setting: its name on the page and its word in the settings file.
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn name(self) -> &'static str;
    fn word(self) -> &'static str;
    fn from_word(word: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.word() == word)
    }
}

/// The range rings on the radar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RadarRings {
    #[default]
    Off,
    Near,
    Far,
}

impl RadarRings {
    /// The rings' distances, in metres: round metres, or round feet in [`Units::Imperial`].
    #[must_use]
    pub const fn metres(self, units: Units) -> &'static [f32] {
        match (self, units) {
            (Self::Off, _) => &[],
            (Self::Near, Units::Metric) => &[10.0, 20.0],
            (Self::Far, Units::Metric) => &[25.0, 50.0],
            // 30 and 60 feet, and 75 and 150.
            (Self::Near, Units::Imperial) => &[9.144, 18.288],
            (Self::Far, Units::Imperial) => &[22.86, 45.72],
        }
    }

    /// Its name in Settings in `units`.
    #[must_use]
    pub const fn name_in(self, units: Units) -> &'static str {
        match (self, units) {
            (Self::Off, _) => "Off",
            (Self::Near, Units::Metric) => "10 m and 20 m",
            (Self::Far, Units::Metric) => "25 m and 50 m",
            (Self::Near, Units::Imperial) => "30 ft and 60 ft",
            (Self::Far, Units::Imperial) => "75 ft and 150 ft",
        }
    }
}

impl Choice for RadarRings {
    const ALL: &'static [Self] = &[Self::Off, Self::Near, Self::Far];
    fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Near => "10 m and 20 m",
            Self::Far => "25 m and 50 m",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Near => "10-20",
            Self::Far => "25-50",
        }
    }
}

/// How the radar's markers look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RadarMarkers {
    /// The game's own squares in its colours.
    Game,
    /// A shape for each kind.
    #[default]
    Shapes,
}

impl Choice for RadarMarkers {
    const ALL: &'static [Self] = &[Self::Game, Self::Shapes];
    fn name(self) -> &'static str {
        match self {
            Self::Game => "Classic",
            Self::Shapes => "Modern",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Shapes => "shapes",
        }
    }
}

/// Where the radar draws the land under its markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MiniMap {
    Off,
    Outdoors,
    /// Outdoors, and in a dungeon the floor the player stands on.
    #[default]
    Dungeons,
}

impl Choice for MiniMap {
    const ALL: &'static [Self] = &[Self::Off, Self::Outdoors, Self::Dungeons];
    fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Outdoors => "Outdoors",
            Self::Dungeons => "Outdoors and in Dungeons",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Outdoors => "outdoors",
            Self::Dungeons => "dungeons",
        }
    }
}

/// Which creatures have a health bar in the name over them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HealthBars {
    Off,
    /// The selection alone.
    Target,
    /// The selection, all monsters, and the players who hit the player lately. Not pets.
    #[default]
    Attackers,
    /// Every creature with a name over it.
    All,
}

impl Choice for HealthBars {
    const ALL: &'static [Self] = &[Self::Off, Self::Target, Self::Attackers, Self::All];
    fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Target => "Target Only",
            Self::Attackers => "Target and Attackers",
            Self::All => "All Nearby",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Target => "target",
            Self::Attackers => "attackers",
            Self::All => "all",
        }
    }
}

/// The Maps and Awareness settings, as the player chose them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub radar_rings: RadarRings,
    pub radar_markers: RadarMarkers,
    pub mini_map: MiniMap,
    pub health_bars: HealthBars,
    /// The player's own debuffs show on a creature's bar.
    pub bar_debuffs: bool,
    /// The quest givers a world marks (DreamWeave) have a mark over their names.
    pub quest_markers: bool,
    /// Everyone's debuffs show from a world that sends them (DreamWeave), not the player's alone.
    pub all_debuffs: bool,
    /// The player's health, stamina and mana as three thin bars on the screen.
    pub own_bars: bool,
    /// The Activity card shows a Thread, a World Event and kill tasks on a world that has them
    /// (DreamWeave).
    pub activity_card: bool,
    /// World Events are announced, and the daily one counted down to.
    pub event_notices: bool,
    /// An announced World Event plays the chat alert's chime.
    pub event_sound: bool,
    /// The world is asked for the health of the creatures nearest the player (Infinite Leaftide).
    pub nearby_health: bool,
    /// The kinds the radar leaves out, a bit for each by its place in [`SHOWN`], and the player's
    /// own corpse after them. They count only under [`MarkerVisibility::Custom`].
    pub radar_hidden: u16,
    /// Marker Visibility as chosen; `None` in a file from before it was offered.
    pub marker_visibility: Option<MarkerVisibility>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            radar_rings: RadarRings::default(),
            radar_markers: RadarMarkers::default(),
            mini_map: MiniMap::default(),
            health_bars: HealthBars::default(),
            bar_debuffs: true,
            quest_markers: true,
            all_debuffs: true,
            own_bars: false,
            activity_card: true,
            event_notices: true,
            event_sound: true,
            nearby_health: false,
            radar_hidden: 0,
            marker_visibility: None,
        }
    }
}

impl Settings {
    /// The settings file's word for `key`.
    #[must_use]
    pub fn get(self, key: &str) -> Option<&'static str> {
        match key {
            "radar-rings" => Some(self.radar_rings.word()),
            "radar-markers" => Some(self.radar_markers.word()),
            "mini-map" => Some(self.mini_map.word()),
            "health-bars" => Some(self.health_bars.word()),
            "bar-debuffs" => Some(if self.bar_debuffs { "true" } else { "false" }),
            QUEST_MARKERS_KEY => Some(if self.quest_markers { "true" } else { "false" }),
            ALL_DEBUFFS_KEY => Some(if self.all_debuffs { "true" } else { "false" }),
            "own-bars" => Some(if self.own_bars { "true" } else { "false" }),
            ACTIVITY_CARD_KEY => Some(if self.activity_card { "true" } else { "false" }),
            EVENT_NOTICES_KEY => Some(if self.event_notices { "true" } else { "false" }),
            EVENT_SOUND_KEY => Some(if self.event_sound { "true" } else { "false" }),
            NEARBY_HEALTH_KEY => Some(if self.nearby_health { "true" } else { "false" }),
            // Written once chosen; before, it follows the boxes ([`Self::marker_mode`]).
            MARKER_VISIBILITY_KEY => self.marker_visibility.map(MarkerVisibility::word),
            _ => Some(if self.ticked(Visible::of_key(key)?) {
                "true"
            } else {
                "false"
            }),
        }
    }

    /// Set `key` from the settings file's word; whether `key` is one of these.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        fn put<C: Choice>(at: &mut C, value: &str) {
            if let Some(c) = C::from_word(value.trim()) {
                *at = c;
            }
        }
        match key {
            "radar-rings" => put(&mut self.radar_rings, value),
            "radar-markers" => put(&mut self.radar_markers, value),
            "mini-map" => put(&mut self.mini_map, value),
            "health-bars" => put(&mut self.health_bars, value),
            "bar-debuffs" => self.bar_debuffs = value.trim() == "true",
            QUEST_MARKERS_KEY => self.quest_markers = value.trim() == "true",
            ALL_DEBUFFS_KEY => self.all_debuffs = value.trim() == "true",
            "own-bars" => self.own_bars = value.trim() == "true",
            ACTIVITY_CARD_KEY => self.activity_card = value.trim() == "true",
            EVENT_NOTICES_KEY => self.event_notices = value.trim() == "true",
            EVENT_SOUND_KEY => self.event_sound = value.trim() == "true",
            NEARBY_HEALTH_KEY => self.nearby_health = value.trim() == "true",
            MARKER_VISIBILITY_KEY => {
                if let Some(m) = MarkerVisibility::from_word(value.trim()) {
                    self.marker_visibility = Some(m);
                }
            }
            _ => {
                let Some(v) = Visible::of_key(key) else {
                    return false;
                };
                if value.trim() == "false" {
                    self.radar_hidden |= v.bit();
                } else {
                    self.radar_hidden &= !v.bit();
                }
            }
        }
        true
    }

    /// The settings file's lines.
    #[must_use]
    pub fn to_text(self) -> String {
        KEYS.iter()
            .map(|k| format!("{k}={}\n", self.get(k).unwrap_or("")))
            .collect()
    }

    /// The rings the radar draws in `state`'s world: none where the world turns them off.
    #[must_use]
    pub fn rings(self, state: &GameState) -> &'static [f32] {
        if state.allows_feature(RINGS_FEATURE) {
            self.radar_rings.metres(crate::ui::waypoint::units())
        } else {
            &[]
        }
    }

    /// Whether the radar draws a shape for each kind in `state`'s world.
    #[must_use]
    pub fn shapes(self, state: &GameState) -> bool {
        self.radar_markers == RadarMarkers::Shapes && state.allows_feature(MARKERS_FEATURE)
    }

    /// Whether the player's own bars show in `state`'s world.
    #[must_use]
    pub fn own_bars(self, state: &GameState) -> bool {
        self.own_bars && state.allows_feature(PLATES_FEATURE)
    }

    /// Whether quest givers are marked in `state`'s world.
    #[must_use]
    pub fn quest_markers(self, state: &GameState) -> bool {
        self.quest_markers && state.allows_feature(PLATES_FEATURE)
    }

    /// Everyone's debuffs, where `state`'s world sends them and the player shows them.
    #[must_use]
    pub fn sent_debuffs(self, state: &GameState) -> Option<&crate::ui::game::SentDebuffs> {
        state.debuff_feed.as_ref().filter(|_| self.all_debuffs)
    }

    /// Marker Visibility as it stands: as chosen, or for a file from before it was offered,
    /// Custom where a box was unticked and All where none was.
    #[must_use]
    pub const fn marker_mode(self) -> MarkerVisibility {
        match self.marker_visibility {
            Some(m) => m,
            None if self.radar_hidden != 0 => MarkerVisibility::Custom,
            None => MarkerVisibility::All,
        }
    }

    /// Whether only the ticked boxes' markers show.
    #[must_use]
    pub const fn custom(self) -> bool {
        matches!(self.marker_mode(), MarkerVisibility::Custom)
    }

    /// Whether the radar shows markers of kind `mark`.
    #[must_use]
    pub const fn shows(self, mark: Mark) -> bool {
        !self.custom() || self.radar_hidden & (1 << mark as u16) == 0
    }

    /// Whether a marker of kind `mark` shows: for a Mule or summoned creature, by the box for the
    /// player's own (`pet` is true) or for other people's.
    #[must_use]
    pub const fn shows_marker(self, mark: Mark, pet: Option<bool>) -> bool {
        match pet {
            Some(true) => self.visible(Visible::YourPets),
            Some(false) => self.visible(Visible::OtherPets),
            None => self.shows(mark),
        }
    }

    /// Whether the markers of box `v` show: all of them under All, else as it is ticked.
    #[must_use]
    pub const fn visible(self, v: Visible) -> bool {
        !self.custom() || self.ticked(v)
    }

    /// Whether the box `v` under Marker Visibility is ticked, kept under All too.
    #[must_use]
    pub const fn ticked(self, v: Visible) -> bool {
        self.radar_hidden & v.bit() == 0
    }

    /// Whether the dungeon maps draw their stairs.
    #[must_use]
    pub const fn shows_stairs(self) -> bool {
        self.visible(Visible::Stairs)
    }

    /// Whether the radar and the map mark the player's own corpse.
    #[must_use]
    pub const fn shows_your_corpse(self) -> bool {
        self.visible(Visible::YourCorpse)
    }

    /// Whether the map marks the journal's pages that have a place.
    #[must_use]
    pub const fn shows_journal_entries(self) -> bool {
        self.visible(Visible::JournalEntries)
    }

    /// Whether the radar marks the corpses of the player's kills.
    #[must_use]
    pub fn kill_corpses(self, state: &GameState) -> bool {
        state.allows_feature(MARKERS_FEATURE)
    }

    /// Whether the radar marks the Mules and summoned creatures the world keeps off it.
    #[must_use]
    pub fn pets(self, state: &GameState) -> bool {
        state.allows_feature(MARKERS_FEATURE)
    }

    /// Whether the radar draws the floor of the dungeon `state` stands in under it.
    #[must_use]
    pub fn dungeon_floor(self, state: &GameState) -> bool {
        self.mini_map == MiniMap::Dungeons
            && state.in_dungeon
            && state.allows_feature(LAND_FEATURE)
            && state.allows_feature(crate::ui::dungeon::FEATURE)
    }

    /// Whether the radar draws the land under it where `state` stands.
    #[must_use]
    pub fn land(self, state: &GameState) -> bool {
        self.mini_map != MiniMap::Off
            && !state.in_dungeon
            && state.here.is_some()
            && state.allows_feature(LAND_FEATURE)
    }
}

/// What a marker stands for, for its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Monster,
    Person,
    Vendor,
    Player,
    Fellow,
    Portal,
    LifeStone,
    Corpse,
    Door,
    Thing,
}

/// The description bits that pick a marker's shape.
pub mod bits {
    pub const VENDOR: u32 = 0x0200;
    pub const DOOR: u32 = 0x1000;
    pub const CORPSE: u32 = 0x2000;
    pub const LIFESTONE: u32 = 0x4000;
    pub const PORTAL: u32 = 0x0004_0000;
}

/// The mark of a blip of `kind` whose description bits are `bitfield`.
#[must_use]
pub const fn mark_of(kind: BlipKind, bitfield: u32, fellow: bool) -> Mark {
    match kind {
        BlipKind::Player | BlipKind::Fellow if fellow => Mark::Fellow,
        BlipKind::Fellow => Mark::Fellow,
        BlipKind::Player => Mark::Player,
        BlipKind::Creature => Mark::Monster,
        _ if bitfield & bits::VENDOR != 0 => Mark::Vendor,
        BlipKind::Npc => Mark::Person,
        _ if bitfield & bits::LIFESTONE != 0 => Mark::LifeStone,
        _ if bitfield & bits::PORTAL != 0 => Mark::Portal,
        BlipKind::Portal => Mark::Portal,
        _ if bitfield & bits::CORPSE != 0 => Mark::Corpse,
        _ if bitfield & bits::DOOR != 0 => Mark::Door,
        _ => Mark::Thing,
    }
}

/// The colour of a mark's shape; a player's is the game's own, which tells player killers apart.
#[must_use]
pub const fn mark_colour(mark: Mark, game: Argb) -> Argb {
    match mark {
        Mark::Monster => 0xFFFF_7050,
        Mark::Person => 0xFFF0_E070,
        Mark::Vendor => 0xFFE8_B040,
        Mark::Player => {
            if game == 0 {
                0xFF70_C0FF
            } else {
                game
            }
        }
        Mark::Fellow => 0xFF66_E58F,
        Mark::Portal => 0xFFD0_90FF,
        Mark::LifeStone => 0xFF90_D0FF,
        Mark::Corpse => 0xFFC8_C8C8,
        Mark::Door => 0xFFE0_9050,
        Mark::Thing => 0xFFE0_E0E0,
    }
}

/// The colours of [`own_ring`] and of the ground inside it.
pub const OWN_RING: Argb = 0xFFFF_FFFF;
pub const OWN_GROUND: Argb = 0xFF10_1418;

/// A filled round of radius `r` about `(cx, cy)`, a row of pixels at a time.
pub fn disc(p: &mut Painter<'_>, (cx, cy): (f32, f32), r: f32, c: Argb) {
    let mut y = -r;
    while y < r {
        let w = (r * r - (y + 0.5) * (y + 0.5)).max(0.0).sqrt();
        p.fill(Rect::new(cx - w, cy + y, 2.0 * w, 1.0), c);
        y += 1.0;
    }
}

/// A ring of radius `r` and width `w` about `(cx, cy)`; `dashed` leaves every other stretch out.
pub fn ring(p: &mut Painter<'_>, (cx, cy): (f32, f32), r: f32, w: f32, c: Argb, dashed: bool) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: a few hundred.
    let n = (r * std::f32::consts::TAU / 1.2).max(8.0) as usize;
    for i in 0..n {
        if dashed && (i / 5) % 2 == 1 {
            continue;
        }
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred.
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (s, co) = (
            pyreal_primitives::num::math::sinf(a),
            pyreal_primitives::num::math::cosf(a),
        );
        p.fill(
            Rect::new(cx + co * r - w / 2.0, cy + s * r - w / 2.0, w, w),
            c,
        );
    }
}

/// A straight stroke of width `w` from `a` to `b`.
pub fn stroke(p: &mut Painter<'_>, a: (f32, f32), b: (f32, f32), w: f32, c: Argb) {
    let len = pyreal_primitives::num::math::hypotf(b.0 - a.0, b.1 - a.1);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: short strokes.
    let n = (len / 0.8).max(1.0) as usize;
    for i in 0..=n {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: short strokes.
        let t = i as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        p.fill(Rect::new(x - w / 2.0, y - w / 2.0, w, w), c);
    }
}

/// `mark`'s shape at `at`, `k` pixels to a layout unit, in `colour`.
pub fn draw_mark(p: &mut Painter<'_>, mark: Mark, at: (f32, f32), k: f32, colour: Argb) {
    let s = 3.5 * k;
    let (x, y) = at;
    let rows = |p: &mut Painter<'_>, r: f32, c: Argb, width: &dyn Fn(f32) -> f32, top: f32| {
        let mut dy = -r;
        while dy <= top {
            let w = width(dy);
            p.fill(Rect::new(x - w, y + dy, 2.0 * w, 1.0), c);
            dy += 1.0;
        }
    };
    match mark {
        Mark::Monster => disc(p, at, s, colour),
        Mark::Person => disc(p, at, s * 0.8, colour),
        Mark::Player => {
            disc(p, at, s + 1.2 * k, WHITE);
            disc(p, at, s, colour);
        }
        Mark::Fellow => {
            let (r, c) = (s + 2.0 * k, s + 0.8 * k);
            rows(p, r, WHITE, &|dy| (dy + r) * 0.6, r * 0.7);
            rows(p, c, colour, &|dy| (dy + c) * 0.6 - 0.4 * k, c * 0.7);
        }
        Mark::Vendor => {
            disc(p, at, s + 0.8 * k, 0xFF60_4010);
            disc(p, at, s, colour);
            p.fill(
                Rect::new(x - 0.5 * k, y - s * 0.6, 1.5 * k, s * 1.2),
                0xFF60_4010,
            );
        }
        Mark::Portal => {
            let r = s + 1.5 * k;
            rows(p, r, colour, &|dy| r - dy.abs(), r);
        }
        Mark::LifeStone => {
            ring(p, at, s + 0.5 * k, 1.4 * k, colour, false);
            disc(p, at, 1.4 * k, colour);
        }
        Mark::Corpse => {
            let r = s * 0.8;
            stroke(p, (x - r, y - r), (x + r, y + r), 1.6 * k, colour);
            stroke(p, (x - r, y + r), (x + r, y - r), 1.6 * k, colour);
        }
        Mark::Door => {
            p.fill(Rect::new(x - s, y - s, 2.0 * s, 2.0 * s), 0xFF60_3010);
            p.fill(
                Rect::new(x - s + 1.0, y - s + 1.0, 2.0 * s - 2.0, 2.0 * s - 2.0),
                colour,
            );
        }
        Mark::Thing => p.fill(
            Rect::new(x - 2.0 * k, y - 2.0 * k, 4.0 * k, 4.0 * k),
            colour,
        ),
    }
}

/// The ring about the player's own Mule and summoned creatures, inside the selection's and clear
/// of the dot, whose rim a player's mark has.
pub fn own_ring(p: &mut Painter<'_>, at: (f32, f32), k: f32) {
    disc(p, at, 6.4 * k, OWN_GROUND);
    ring(p, at, 5.8 * k, 1.3 * k, OWN_RING, false);
}

/// The game's blip for `mark` on the Classic radar: the shape and colour it gives that kind most
/// often.
#[must_use]
pub const fn classic_look(mark: Mark) -> (pyreal_ui_logic::radar::BlipShape, Argb) {
    use pyreal_ui_logic::radar::{semantic as c, BlipShape};
    let (shape, colour) = match mark {
        Mark::Monster => (BlipShape::Default, c::CREATURE),
        Mark::Person => (BlipShape::Default, c::NPC),
        Mark::Vendor => (BlipShape::Default, c::VENDOR),
        Mark::Fellow => (BlipShape::Fellowship, c::FELLOWSHIP),
        Mark::Portal => (BlipShape::Default, c::PORTAL),
        Mark::LifeStone => (BlipShape::Default, c::LIFE_STONE),
        Mark::Player | Mark::Corpse | Mark::Door | Mark::Thing => (BlipShape::Default, c::DEFAULT),
    };
    (shape, 0xFF00_0000 | colour.hex)
}

/// A marker of kind `mark` at `at` as the radar draws it, in its shape when `shapes` and as the
/// game's blip otherwise: what the Interface options show before each kind's name.
pub fn draw_sample(p: &mut Painter<'_>, mark: Mark, at: (f32, f32), k: f32, shapes: bool) {
    if shapes {
        draw_mark(p, mark, at, k, mark_colour(mark, 0));
        return;
    }
    let (shape, colour) = classic_look(mark);
    let cell = 2.0 * k;
    for (dx, dy) in shape.pixels() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a blip's few pixels.
        let (x, y) = (at.0 + dx as f32 * cell, at.1 + dy as f32 * cell);
        p.fill(
            Rect::new(x - cell / 2.0, y - cell / 2.0, cell, cell),
            colour,
        );
    }
}

/// A see-through arrowhead on the marker at `at`, drawn with it so it fades with it: pointing up
/// for a marker on a level above and down for one below, two stacked for two or more levels away.
pub fn level_sign(p: &mut Painter<'_>, at: (f32, f32), k: f32, (up, two): (bool, bool)) {
    let (half, tall) = if two {
        (2.6 * k, 2.4 * k)
    } else {
        (3.0 * k, 3.2 * k)
    };
    let head = |p: &mut Painter<'_>, top: f32| {
        let mut dy = 0.0;
        while dy < tall {
            let t = (dy + 0.5) / tall;
            let w = half * if up { t } else { 1.0 - t };
            p.fill(Rect::new(at.0 - w, top + dy, 2.0 * w, 1.0), 0xBFFF_F6E4);
            dy += 1.0;
        }
    };
    if two {
        let step = 1.7 * k;
        let top = at.1 - (tall + step) / 2.0;
        head(p, top);
        head(p, top + step);
    } else {
        head(p, at.1 - tall / 2.0);
    }
}

/// Half of each stair bar's width in layout units, the far bar first, for stairs that climb from
/// the level shown: narrowing as they climb. Stairs down widen as they go down.
const STAIR_STEPS: [f32; 3] = [1.5, 3.0, 4.5];

/// The bars of a stair sign at `at`, `k` pixels a layout unit, across the way the stairs run,
/// `way` (a unit step on the screen from where they are drawn toward their other end): each
/// bar's two ends, the far bar first, `grow` longer at each end. Shortest at the far end for
/// stairs that climb from the level shown, widest there for stairs down.
#[must_use]
pub fn stair_bars(
    at: (f32, f32),
    k: f32,
    (up, way): (bool, (f32, f32)),
    grow: f32,
) -> [((f32, f32), (f32, f32)); 3] {
    let (bar, gap) = (1.6 * k, 1.4 * k);
    let across = (-way.1, way.0);
    std::array::from_fn(|i| {
        let half = STAIR_STEPS[if up { i } else { 2 - i }] * k + grow - bar / 2.0;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: three bars.
        let along = (bar + gap) * (1.0 - i as f32);
        let mid = (at.0 + way.0 * along, at.1 + way.1 * along);
        (
            (mid.0 - across.0 * half, mid.1 - across.1 * half),
            (mid.0 + across.0 * half, mid.1 + across.1 * half),
        )
    })
}

/// Stairs at `at` as [`stair_bars`] has them, outlined to stand out on any floor: each bar one
/// rectangle turned to lie across the way, square at its ends on a slant too.
pub fn stair_sign(p: &mut Painter<'_>, at: (f32, f32), k: f32, up: bool, way: (f32, f32)) {
    let bar = 1.6 * k;
    for (grow, colour) in [(1.0 * k, 0xB000_0000), (0.0, 0xE6FF_F6E4)] {
        for (a, b) in stair_bars(at, k, (up, way), grow) {
            let w = bar + 2.0 * grow;
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = pyreal_primitives::num::math::hypotf(dx, dy) + w;
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            if dy.abs() < 1e-3 * long {
                p.fill(
                    Rect::new(mid.0 - long / 2.0, mid.1 - w / 2.0, long, w),
                    colour,
                );
            } else if dx.abs() < 1e-3 * long {
                p.fill(
                    Rect::new(mid.0 - w / 2.0, mid.1 - long / 2.0, w, long),
                    colour,
                );
            } else {
                let r = Rect::new(mid.0 - long / 2.0, mid.1 - w / 2.0, long, w);
                p.fill_turned(r, colour, pyreal_primitives::num::math::atan2f(dy, dx));
            }
        }
    }
}

/// Multiply the opacity of everything drawn since `from` (the list's mark) by `a`.
pub fn fade_from(p: &mut Painter<'_>, from: usize, a: f32) {
    if a >= 1.0 {
        return;
    }
    for q in p.list.quads.get_mut(from..).unwrap_or_default() {
        q.colour = crate::draw::with_alpha(q.colour, a);
    }
}

/// The rings at `metres` on a radar centred on `centre` whose `radius` pixels reach `range`
/// metres, each named at its lower right; those past the rim are left out.
pub fn draw_rings(
    p: &mut Painter<'_>,
    centre: (f32, f32),
    radius: f32,
    range: f32,
    metres: &[f32],
) {
    let k = p.scale;
    let label = crate::ui::paint::TextStyle::new(crate::art::Family::Body, 10.0, 0xD0F0_E6C8)
        .edge(0xFF00_0000);
    for &m in metres {
        let r = m / range * radius;
        if r > radius - 2.0 * k || r < 18.0 * k {
            continue;
        }
        ring(p, centre, r, 1.0 * k, 0x80F0_E6C8, true);
        let text = crate::ui::waypoint::distance_text(f64::from(m));
        let w = p.measure(&label, &text);
        p.text(
            &label,
            centre.0 + r * 0.707 - w / 2.0 + 2.0 * k,
            centre.1 + r * 0.707 - 4.0 * k,
            &text,
        );
    }
}

/// How far from where the land was drawn the radar may move before it is drawn again, in its
/// pixels.
const REDRAW_PIXELS: f32 = 0.6;

/// A round picture's key, where it was drawn about, what from, its reach and its radius.
type Drawn = (String, (f64, f64), u64, f32, f32);

/// A round picture under the radar: the land outdoors or a dungeon's floor about where the
/// player stands, at the radar's own size, drawn again as the player moves.
#[derive(Debug, Default)]
pub struct Ground {
    /// The picture's key, where it was drawn about in metres (north, east), what it was drawn
    /// from, its reach in metres and its radius in pixels.
    drawn: Option<Drawn>,
    serial: u64,
}

impl Ground {
    /// Whether a picture is drawn under the radar.
    #[must_use]
    pub fn is_drawn(&self) -> bool {
        self.drawn.is_some()
    }

    /// Let the picture go, so the art does not keep it.
    pub fn let_go(&mut self, art: &crate::art::Art) {
        if let Some((key, ..)) = self.drawn.take() {
            art.let_go(&key);
        }
    }

    /// The picture `make` draws about `here` (metres north and east) on a radar centred on
    /// `centre`, `radius` pixels reaching `range` metres, turned to `heading` (degrees clockwise
    /// from north up the radar). It is drawn again when the player has moved, or `from` (what it
    /// is drawn from) has changed.
    pub fn draw(
        &mut self,
        p: &mut Painter<'_>,
        (here, from): ((f64, f64), u64),
        centre: (f32, f32),
        (radius, range, heading): (f32, f32, f32),
        make: impl FnOnce() -> Image,
    ) {
        let per_pixel = range / radius.max(1.0);
        let stale = self.drawn.as_ref().is_none_or(|(_, at, was, reach, r)| {
            #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres within the world.
            let moved = pyreal_primitives::num::math::hypotf(
                (here.0 - at.0) as f32,
                (here.1 - at.1) as f32,
            );
            *was != from
                || (*reach - range).abs() > 0.01
                || (*r - radius).abs() > 0.5
                || moved > per_pixel * REDRAW_PIXELS
        });
        if stale {
            self.let_go(p.art);
            // One count for every radar, so two interfaces sharing art never share a key.
            static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            self.serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let key = format!("awareness.ground.{}", self.serial);
            let image = make();
            p.art.cached(&key, || Some(image));
            self.drawn = Some((key, here, from, range, radius));
        }
        let Some((key, at, ..)) = &self.drawn else {
            return;
        };
        let Some(sprite) = p.art.cached(key, || None) else {
            return;
        };
        // Where the picture's middle stands now, the player having moved since it was drawn.
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: a metre or less.
        let (north, east) = (
            (at.0 - here.0) as f32 / per_pixel,
            (at.1 - here.1) as f32 / per_pixel,
        );
        let turn = (-heading).to_radians();
        let (s, c) = (
            pyreal_primitives::num::math::sinf(turn),
            pyreal_primitives::num::math::cosf(turn),
        );
        let (dx, dy) = (east * c + north * s, east * s - north * c);
        let side = 2.0 * radius;
        p.sprite_turned(
            &sprite,
            Rect::new(centre.0 + dx - radius, centre.1 + dy - radius, side, side),
            WHITE,
            turn,
        );
    }
}

/// How bright the land is under the markers, so they stay clear on it.
const LAND_DIM: f32 = 0.62;

/// How far past the radar's reach its square of the map goes, as a share of the reach, so the
/// player walks on a while before it is drawn again.
const LAND_MARGIN: f32 = 1.4;

/// How far the player walks, as a share of the reach, before it is drawn again.
const LAND_AGAIN: f32 = 0.2;

/// How much of the map's colour is kept, the rest grey, so the markers stay clear on it.
const LAND_COLOUR: f32 = 0.75;

/// A square of the world map: its middle in metres north and east of 0N 0E, how many metres it is
/// across and how many pixels a side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Square {
    pub at: (f64, f64),
    pub across: f32,
    pub size: u32,
}

/// The square to draw at `at` for a radar `radius` pixels reaching `range` metres: `last` again
/// while it still serves, so the map is not drawn again for nothing.
#[must_use]
pub fn land_square(last: Option<Square>, at: (f64, f64), range: f32, radius: f32) -> Square {
    let across = (2.0 * range * LAND_MARGIN / 25.0).ceil() * 25.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 128 to 512.
    let size = ((2.0 * radius * LAND_MARGIN / 64.0).ceil() * 64.0).clamp(128.0, 512.0) as u32;
    if let Some(l) = last {
        let (n, e) = (at.0 - l.at.0, at.1 - l.at.1);
        if (l.across - across).abs() < 0.5
            && l.size == size
            && n.abs().max(e.abs()) < f64::from(range * LAND_AGAIN)
        {
            return l;
        }
    }
    Square { at, across, size }
}

/// The square of the world map the radar's round is cut from, kept while it serves.
#[derive(Debug, Default)]
pub struct Land {
    /// The map it is of, the square, and its pixels, blue, green, red and alpha.
    drawn: Option<(Arc<WorldMap>, Square, Vec<u8>)>,
    /// Counts the squares drawn.
    serial: u64,
}

impl Land {
    /// Let the square go.
    pub fn let_go(&mut self) {
        self.drawn = None;
    }

    /// The square kept.
    #[must_use]
    pub fn square(&self) -> Option<Square> {
        self.drawn.as_ref().map(|(_, s, _)| *s)
    }

    /// The square of `map` for a radar `radius` pixels reaching `range` metres about `at`: the one
    /// kept while it serves, or drawn now.
    pub fn follow(
        &mut self,
        map: &Arc<WorldMap>,
        at: (f64, f64),
        range: f32,
        radius: f32,
    ) -> Cut<'_> {
        let kept = self.drawn.take().filter(|(was, ..)| Arc::ptr_eq(was, map));
        let square = land_square(kept.as_ref().map(|(_, s, _)| *s), at, range, radius);
        let kept = kept.filter(|(_, s, _)| *s == square);
        if kept.is_none() {
            self.serial += 1;
        }
        let (_, square, bgra) = self.drawn.insert(kept.unwrap_or_else(|| {
            let place = (square.at.0 / 240.0, square.at.1 / 240.0);
            let pixels = map.about(place, square.across, square.size as usize);
            (Arc::clone(map), square, pixels.bgra)
        }));
        Cut {
            square,
            bgra,
            serial: self.serial,
        }
    }
}

/// The square a round is cut from.
#[derive(Debug, Clone, Copy)]
pub struct Cut<'a> {
    square: &'a Square,
    bgra: &'a [u8],
    /// Which square this is, for [`Ground::draw`].
    pub serial: u64,
}

impl Cut<'_> {
    /// The round about `at` on a radar `radius` pixels reaching `range` metres.
    #[must_use]
    pub fn round(&self, at: (f64, f64), range: f32, radius: f32) -> Image {
        #[allow(clippy::cast_possible_truncation)] // LINT-OK: metres within the square.
        let offset = (
            (at.0 - self.square.at.0) as f32,
            (at.1 - self.square.at.1) as f32,
        );
        land_round((self.square, self.bgra), offset, range, radius)
    }
}

/// The round under a radar `radius` pixels reaching `range` metres, cut from `square`, drawn as
/// `pixels`, about `offset` (metres north and east of its middle), north up, dimmed and greyed a
/// little.
fn land_round(
    (square, pixels): (&Square, &[u8]),
    offset: (f32, f32),
    range: f32,
    radius: f32,
) -> Image {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: hundreds.
    let side = (2.0 * radius).ceil().max(2.0) as usize;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
    let half = side as f32 / 2.0;
    let n = square.size as usize;
    let mut bgra = vec![0u8; side * side * 4];
    if n == 0 || pixels.len() < n * n * 4 {
        return Image {
            width: u32::try_from(side).unwrap_or(0),
            height: u32::try_from(side).unwrap_or(0),
            bgra,
        };
    }
    #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
    let per_metre = n as f32 / square.across;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
    let (cx, cy) = (
        n as f32 / 2.0 + offset.1 * per_metre,
        n as f32 / 2.0 - offset.0 * per_metre,
    );
    let at =
        |x: usize, y: usize, c: usize| f32::from(pixels[(y.min(n - 1) * n + x.min(n - 1)) * 4 + c]);
    for row in 0..side {
        for col in 0..side {
            #[allow(clippy::cast_precision_loss)] // LINT-OK: hundreds of pixels.
            let (px, py) = (col as f32 + 0.5 - half, row as f32 + 0.5 - half);
            let r = pyreal_primitives::num::math::hypotf(px, py) / half;
            if r > 1.0 {
                continue;
            }
            let (fx, fy) = (
                (cx + px / half * range * per_metre - 0.5).max(0.0),
                (cy + py / half * range * per_metre - 0.5).max(0.0),
            );
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: pixels.
            let (ix, iy) = (fx as usize, fy as usize);
            let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
            let mut v = [0.0f32; 3];
            for (c, out) in v.iter_mut().enumerate() {
                *out = at(ix, iy, c) * (1.0 - tx) * (1.0 - ty)
                    + at(ix + 1, iy, c) * tx * (1.0 - ty)
                    + at(ix, iy + 1, c) * (1.0 - tx) * ty
                    + at(ix + 1, iy + 1, c) * tx * ty;
            }
            let grey = 0.114 * v[0] + 0.587 * v[1] + 0.299 * v[2];
            let i = (row * side + col) * 4;
            for c in 0..3 {
                let shade = (grey + (v[c] - grey) * LAND_COLOUR) * LAND_DIM;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // LINT-OK: a colour channel, clamped.
                {
                    bgra[i + c] = shade.round().clamp(0.0, 255.0) as u8;
                }
            }
            let edge = ((1.0 - r) * half).clamp(0.0, 1.0);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: alpha.
            {
                bgra[i + 3] = (edge * 235.0).round() as u8;
            }
        }
    }
    Image {
        width: u32::try_from(side).unwrap_or(0),
        height: u32::try_from(side).unwrap_or(0),
        bgra,
    }
}

/// How far apart, in seconds, a kill line and its corpse's coming may be.
const KILL_CORPSE_SECONDS: f64 = 20.0;

/// The creature a corpse's name tells of: "Corpse of" or "Treasure of" and its name.
#[must_use]
pub fn corpse_of(name: &str) -> Option<&str> {
    ["Corpse of ", "Treasure of "]
        .iter()
        .find_map(|p| name.trim().strip_prefix(p))
        .map(crate::ui::monsters::plain_name)
        .filter(|n| !n.is_empty())
}

/// The corpses of the player's own kills, which the radar shows though the game's radar does
/// not: each kill line claims a corpse of that name that comes within
/// [`KILL_CORPSE_SECONDS`] of it.
#[derive(Debug, Default)]
pub struct Kills {
    /// Kills not yet matched to a corpse: the name, lowercased, and when.
    kills: Vec<(String, f64)>,
    /// Corpses not yet matched to a kill: the creature's name, lowercased, and when first seen.
    corpses: std::collections::HashMap<pyreal_primitives::ObjectId, (String, f64)>,
    /// Every corpse seen, so one is matched only when it first comes.
    seen: std::collections::HashSet<pyreal_primitives::ObjectId>,
    /// The corpses of the player's kills still in the world.
    pub ours: std::collections::HashSet<pyreal_primitives::ObjectId>,
}

impl Kills {
    /// Reads this frame's kill lines and the corpses about the player at `now` (seconds).
    pub fn follow(&mut self, state: &GameState, now: f64) {
        for line in crate::ui::combat_numbers::frame_lines(state) {
            if let Some(kill) = crate::ui::combat_numbers::killed(line.chat_type, &line.text) {
                let name = crate::ui::monsters::plain_name(&kill.name).to_lowercase();
                self.kills.push((name, now));
            }
        }
        let mut present = std::collections::HashSet::new();
        for t in &state.targets {
            if !state
                .blip_bits
                .get(&t.id)
                .is_some_and(|b| b & bits::CORPSE != 0)
            {
                continue;
            }
            present.insert(t.id);
            if self.seen.insert(t.id) {
                if let Some(of) = corpse_of(&t.name) {
                    self.corpses.insert(t.id, (of.to_lowercase(), now));
                }
            }
        }
        // Each kill takes the corpse of its name nearest it in time.
        let mut i = 0;
        while i < self.kills.len() {
            let (name, at) = &self.kills[i];
            let found = self
                .corpses
                .iter()
                .filter(|(_, (n, t))| n == name && (t - at).abs() <= KILL_CORPSE_SECONDS)
                .min_by(|a, b| ((a.1).1 - at).abs().total_cmp(&((b.1).1 - at).abs()))
                .map(|(id, _)| *id);
            if let Some(id) = found {
                self.corpses.remove(&id);
                self.ours.insert(id);
                self.kills.swap_remove(i);
            } else {
                i += 1;
            }
        }
        self.kills.retain(|(_, t)| now - t <= KILL_CORPSE_SECONDS);
        self.corpses
            .retain(|id, (_, t)| now - *t <= KILL_CORPSE_SECONDS && present.contains(id));
        self.seen.retain(|id| present.contains(id));
        self.ours.retain(|id| present.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The square is drawn again only once the player has walked a fifth of the reach, or the radar
    /// zoomed.
    #[test]
    fn the_map_s_square_is_kept_until_the_player_has_walked_on_or_zoomed() {
        let first = land_square(None, (10_128.0, 8_076.0), 77.0, 120.0);
        assert!(first.across >= 2.0 * 77.0 * LAND_MARGIN);
        assert_eq!(first.size % 64, 0);
        let near = land_square(Some(first), (10_123.0, 8_086.0), 77.0, 120.0);
        assert_eq!(near, first, "ten metres on, the same square serves");
        let far = land_square(Some(first), (10_128.0, 8_096.0), 77.0, 120.0);
        assert_ne!(far.at, first.at, "twenty metres on, a new one is drawn");
        let zoomed = land_square(Some(first), (10_128.0, 8_076.0), 154.0, 120.0);
        assert!(zoomed.across > first.across);
        let big = land_square(None, (10_128.0, 8_076.0), 300.0, 400.0);
        assert_eq!(big.size, 512, "never more than 512 pixels");
    }

    /// The round is cut about the player from where they stand in the square: a mark 20 metres
    /// east of the square's middle is at the round's middle once the player stands on it.
    #[test]
    fn the_round_is_cut_from_the_square_about_the_player() {
        let size = 128u32;
        let n = size as usize;
        let mut bgra = vec![0u8; n * n * 4];
        // 200 metres across: a pixel is 1.5625 m; 20 m east is 12.8 pixels.
        for (y, x) in [(64usize, 76usize), (64, 77), (63, 76), (63, 77)] {
            bgra[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
        let square = Square {
            at: (0.0, 0.0),
            across: 200.0,
            size,
        };
        let round = land_round((&square, &bgra), (0.0, 20.0), 50.0, 32.0);
        assert_eq!((round.width, round.height), (64, 64));
        let px = |x: usize, y: usize| round.bgra[(y * 64 + x) * 4];
        assert!(px(32, 32) > 100, "the mark is under the player");
        assert!(px(8, 32) < 10, "and nowhere else");
        assert_eq!(round.bgra[3], 0, "the corners are cut away");
    }

    #[test]
    fn each_setting_reads_back_the_word_it_writes_and_unknown_words_change_nothing() {
        let mut s = Settings {
            radar_rings: RadarRings::Far,
            radar_markers: RadarMarkers::Shapes,
            mini_map: MiniMap::Outdoors,
            health_bars: HealthBars::All,
            bar_debuffs: false,
            quest_markers: false,
            all_debuffs: false,
            own_bars: true,
            activity_card: false,
            event_notices: false,
            event_sound: false,
            nearby_health: true,
            radar_hidden: 0b10_1000_0001,
            marker_visibility: Some(MarkerVisibility::Custom),
        };
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("key=value");
            assert!(back.set(k, v));
        }
        assert_eq!(back, s);
        assert!(s.set("radar-rings", "sideways"));
        assert_eq!(s.radar_rings, RadarRings::Far);
        assert!(!s.set("radar-zoom", "2"));
        // Monsters, corpses and other things left out; the rest shown.
        assert!(!s.shows(Mark::Monster) && !s.shows(Mark::Corpse) && !s.shows(Mark::Thing));
        assert!(s.shows(Mark::Person) && s.shows(Mark::Door));
        assert!(s.set("radar-show-monsters", "true"));
        assert!(s.shows(Mark::Monster));
        assert!(Settings::default()
            .to_text()
            .contains("radar-show-doors=true\n"));
    }

    #[test]
    fn a_world_that_turns_a_feature_off_has_the_radar_draw_as_retail_does() {
        use pyreal_plugin_api::{FeatureRule, WorldPolicy};
        let s = Settings {
            radar_rings: RadarRings::Near,
            radar_markers: RadarMarkers::Shapes,
            mini_map: MiniMap::Outdoors,
            ..Settings::default()
        };
        let mut state = GameState {
            here: Some((42.0, 33.0)),
            ..GameState::default()
        };
        assert_eq!(s.rings(&state), &[10.0, 20.0]);
        assert!(s.shapes(&state) && s.land(&state));
        state.in_dungeon = true;
        assert!(!s.land(&state));
        state.in_dungeon = false;
        let mut policy = WorldPolicy::published(std::collections::BTreeMap::new());
        for key in [RINGS_FEATURE, MARKERS_FEATURE, LAND_FEATURE] {
            policy.features.insert(key.into(), FeatureRule::Deny);
        }
        state.world_policy = std::sync::Arc::new(policy);
        assert!(s.rings(&state).is_empty());
        assert!(!s.shapes(&state) && !s.land(&state));
    }

    #[test]
    fn a_corpse_s_name_tells_of_the_creature() {
        assert_eq!(
            corpse_of("Corpse of Drudge Skulker"),
            Some("Drudge Skulker")
        );
        assert_eq!(
            corpse_of("Treasure of the Olthoi Queen"),
            Some("Olthoi Queen")
        );
        assert_eq!(corpse_of("Drudge Skulker"), None);
        assert_eq!(corpse_of("Corpse of "), None);
    }

    #[test]
    fn the_corpses_of_the_player_s_kills_are_kept_and_no_others() {
        use crate::ui::game::{Blip, ChatLine};
        use pyreal_primitives::ObjectId;
        let corpse = |id: u32, name: &str| Blip {
            id: ObjectId(id),
            dx: 3.0,
            dy: 4.0,
            kind: BlipKind::Item,
            colour: 0,
            shape: 0,
            name: name.into(),
        };
        let frame = |corpses: &[Blip], lines: &[&str]| {
            let mut state = GameState {
                targets: corpses.to_vec(),
                ..GameState::default()
            };
            for c in corpses {
                state.blip_bits.insert(c.id, bits::CORPSE);
            }
            state.new_chat = lines
                .iter()
                .map(|t| ChatLine {
                    chat_type: 0,
                    text: (*t).into(),
                    window: 0,
                })
                .collect();
            state
        };
        let mut kills = Kills::default();
        // Someone else's corpse, there before any kill of that name.
        let old = corpse(1, "Corpse of Drudge Skulker");
        kills.follow(&frame(std::slice::from_ref(&old), &[]), 0.0);
        kills.follow(
            &frame(std::slice::from_ref(&old), &["You killed Drudge Skulker!"]),
            30.0,
        );
        assert!(kills.ours.is_empty());
        // The kill's corpse comes a few seconds after the line; a second of that name is not it.
        let mine = corpse(2, "Corpse of Drudge Skulker");
        let other = corpse(3, "Corpse of Drudge Skulker");
        kills.follow(&frame(&[old.clone(), mine.clone()], &[]), 33.0);
        kills.follow(
            &frame(&[old.clone(), mine.clone(), other.clone()], &[]),
            34.0,
        );
        assert_eq!(kills.ours, [ObjectId(2)].into_iter().collect());
        // A corpse that is not a creature's, or a kill of another name, is not matched.
        kills.follow(
            &frame(std::slice::from_ref(&mine), &["You killed Banderling!"]),
            40.0,
        );
        kills.follow(
            &frame(&[mine.clone(), corpse(4, "Corpse of Mosswart")], &[]),
            41.0,
        );
        assert_eq!(kills.ours.len(), 1);
        // Gone once the corpse is.
        kills.follow(&frame(&[], &[]), 50.0);
        assert!(kills.ours.is_empty());
    }

    #[test]
    fn a_marker_s_shape_follows_what_its_description_says_it_is() {
        assert_eq!(mark_of(BlipKind::Creature, 0, false), Mark::Monster);
        assert_eq!(mark_of(BlipKind::Npc, bits::VENDOR, false), Mark::Vendor);
        assert_eq!(mark_of(BlipKind::Npc, 0, false), Mark::Person);
        assert_eq!(mark_of(BlipKind::Player, 0, true), Mark::Fellow);
        assert_eq!(
            mark_of(BlipKind::Portal, bits::LIFESTONE, false),
            Mark::LifeStone
        );
        assert_eq!(mark_of(BlipKind::Item, bits::CORPSE, false), Mark::Corpse);
        assert_eq!(mark_of(BlipKind::Item, bits::DOOR, false), Mark::Door);
        // A player keeps the game's colour, which tells a player killer apart.
        assert_eq!(mark_colour(Mark::Player, 0xFFFF_0000), 0xFFFF_0000);
    }

    #[test]
    fn each_kind_has_a_classic_blip_in_the_game_s_colour_and_keeps_its_settings_key() {
        use pyreal_ui_logic::radar::BlipShape;
        for (mark, _, _) in SHOWN {
            let (shape, colour) = classic_look(mark);
            assert!(!shape.pixels().is_empty(), "{mark:?} draws");
            assert_eq!(colour >> 24, 0xFF, "{mark:?} is opaque");
        }
        assert_eq!(
            classic_look(Mark::Monster),
            (BlipShape::Default, 0xFFFF_AB00)
        );
        assert_eq!(
            classic_look(Mark::Fellow),
            (BlipShape::Fellowship, 0xFF00_FF00)
        );
        assert_eq!(classic_look(Mark::Portal).1, 0xFFBF_63FF);
        // The rows' new names leave the saved choices' keys as they were.
        assert_eq!(KEYS[1], "radar-markers");
        assert_eq!(SHOWN[0].2, "radar-show-monsters");
        assert_eq!(SHOWN[9].2, "radar-show-things");
    }

    #[test]
    fn marker_visibility_is_all_until_custom_and_an_older_file_with_a_box_off_reads_custom() {
        let mut s = Settings::default();
        assert_eq!(s.marker_mode(), MarkerVisibility::All);
        assert!(s.shows_stairs() && s.shows(Mark::Monster));
        // A file from before the choice, with a box unticked: Custom, as it was shown.
        assert!(s.set(STAIRS.1, "false"));
        assert_eq!(s.marker_mode(), MarkerVisibility::Custom);
        assert!(!s.shows_stairs() && s.shows(Mark::Monster));
        // All shows every marker and keeps the boxes as they were.
        assert!(s.set(MARKER_VISIBILITY_KEY, "all"));
        assert!(s.shows_stairs() && !s.ticked(Visible::Stairs));
        assert_eq!(s.get(MARKER_VISIBILITY_KEY), Some("all"));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("key=value");
            back.set(k, v);
        }
        assert_eq!(back, s, "read back");
        // Not chosen yet, it is not written, and reads back unchosen.
        let fresh = Settings::default();
        assert_eq!(fresh.get(MARKER_VISIBILITY_KEY), None);
        let n = Visible::ALL.len();
        assert_eq!(Visible::ALL[n - 4], Visible::Kind(8), "Doors");
        assert_eq!(Visible::ALL[n - 3], Visible::Stairs, "then Stairs");
    }

    #[test]
    fn journal_entries_have_a_box_of_their_own_kept_in_the_settings() {
        let mut s = Settings::default();
        assert!(s.shows_journal_entries(), "shown at first");
        assert!(s.set(JOURNAL_ENTRIES.1, "false"));
        assert!(!s.shows_journal_entries() && s.shows_your_corpse() && s.shows(Mark::Thing));
        assert_eq!(s.get(JOURNAL_ENTRIES.1), Some("false"));
        assert!(s.to_text().contains("radar-show-journal-entries=false"));
        let n = Visible::ALL.len();
        assert_eq!(Visible::ALL[n - 2], Visible::JournalEntries);
        assert_eq!(
            Visible::ALL[n - 1].caption(),
            "Other Things",
            "Other Things last"
        );
    }

    #[test]
    fn mules_and_summons_have_boxes_of_their_own_apart_from_monsters_and_people() {
        let mut s = Settings::default();
        assert!(s.set("radar-show-monsters", "false") && s.set("radar-show-people", "false"));
        assert!(!s.shows_marker(Mark::Monster, None) && !s.shows_marker(Mark::Person, None));
        assert!(s.shows_marker(Mark::Monster, Some(true)));
        assert!(s.shows_marker(Mark::Person, Some(false)));
        assert!(s.set(OTHER_PETS.1, "false"));
        assert!(s.shows_marker(Mark::Person, Some(true)));
        assert!(!s.shows_marker(Mark::Person, Some(false)));
        assert!(s.set(YOUR_PETS.1, "false"));
        assert!(!s.shows_marker(Mark::Monster, Some(true)));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("key=value");
            back.set(k, v);
        }
        assert_eq!(back, s);
    }

    #[test]
    fn your_corpse_has_a_box_of_its_own_after_the_creatures_corpses() {
        let mut s = Settings::default();
        assert!(s.shows_your_corpse());
        assert!(s.set(YOUR_CORPSE.1, "false"));
        assert!(!s.shows_your_corpse() && s.shows(Mark::Corpse) && s.shows(Mark::Door));
        assert_eq!(s.get(YOUR_CORPSE.1), Some("false"));
        assert!(s.to_text().contains("radar-show-your-corpse=false\n"));
        let mut back = Settings::default();
        for line in s.to_text().lines() {
            let (k, v) = line.split_once('=').expect("key=value");
            back.set(k, v);
        }
        assert_eq!(back, s);
        let at = |v| Visible::ALL.iter().position(|x| *x == v);
        assert_eq!(
            at(Visible::YourCorpse),
            Some(at(Visible::Kind(7)).unwrap() + 1)
        );
        assert_eq!(Visible::Kind(7).caption(), "Creature Corpses");
    }

    #[test]
    fn the_radar_rings_stand_at_round_feet_in_imperial() {
        use crate::ui::waypoint::{distance_in, Units};
        assert_eq!(RadarRings::Near.metres(Units::Metric), [10.0, 20.0]);
        let feet: Vec<String> = RadarRings::Far
            .metres(Units::Imperial)
            .iter()
            .map(|m| distance_in(f64::from(*m), Units::Imperial))
            .collect();
        assert_eq!(feet, ["75 ft", "150 ft"]);
        assert_eq!(RadarRings::Near.name_in(Units::Imperial), "30 ft and 60 ft");
    }
}
