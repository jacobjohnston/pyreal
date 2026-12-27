//! The Exploration Markers of the Dereth Exploration quest, for the Journal's Exploration tab: the
//! hundred of the End of Retail worlds, and those this character has found.
//!
//! A world keeps a character's finds as ten quest stamps, `ExplorationMarkersFoundInGroupA` to
//! `J`, whose solves are not a count but one bit for each of the group's ten markers
//! ([`MARKERS`] is in their order). They come with its quests ([`JournalView::quests`]). A marker
//! used while Pyreal runs is known from what the world says then, and where the character stands.
//!
//! Kept per world and character in a small text file in the settings folder ([`file_name`]).
//!
//! [`JournalView::quests`]: pyreal_client_contract::journal::JournalView::quests

use std::path::{Path, PathBuf};

use pyreal_client_contract::overlay::AwakePlace;

use crate::ui::game::GameState;
use crate::ui::panels::map::spot_in;

/// The groups of ten the world keeps the finds in.
pub const GROUPS: usize = 10;
/// How far, in metres, the character may stand from the marker it uses.
const REACH: f32 = 20.0;
/// How many finds earn each of Sean the Speedy's rewards.
pub const REWARD_EVERY: u32 = 10;

/// What the world says when a marker is used the first time, and after that.
const DISCOVERED: &str = "You have discovered an Exploration Marker!";
const ALREADY: &str = "You discovered this marker already.";
/// The start of the line with how many the character has found, from a marker and from Sean.
const TOTAL: &str = "You have found a total of ";
/// The start of what Sean the Speedy says.
const SEAN_SAYS: &str = "Sean the Speedy tells you, ";
/// The quest stamps' names in lower case: a group's without its letter, the total, the rewards
/// given (a bit each), and the talk with Sean before which a marker does nothing.
const GROUP_STAMP: &str = "explorationmarkersfoundingroup";
const TOTAL_STAMP: &str = "explorationmarkersfound";
const REWARDS_STAMP: &str = "explorationmarkersgroups";
const SEAN_STAMP: &str = "foundseanthespeedy";

/// The sets of five that earn a title of their own.
const NONE: Option<&str> = None;
const CLIMBER: Option<&str> = Some("Mountain Climber");
const PARTY: Option<&str> = Some("Party-Goer");
const CRATER: Option<&str> = Some("Crater Crasher");
const SPELUNKER: Option<&str> = Some("Spelunker");
const SKY: Option<&str> = Some("Sky Diver");
const DAREDEVIL: Option<&str> = Some("Daredevil");

/// One marker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub name: &'static str,
    /// The title its set of five earns.
    pub theme: Option<&'static str>,
    /// Where it stands: its cell, and the metres into its landblock.
    pub cell: u32,
    pub at: (f32, f32, f32),
    /// The way into its dungeon in map coordinates, `(ns, ew)`; `None` for one on the map itself.
    pub way_in: Option<(f64, f64)>,
    /// The level three in four of the creatures round it, or in its dungeon, are at or below in
    /// the world's data; 0 where none live near.
    pub level: u16,
}

impl Marker {
    /// Its place on the map, `(ns, ew)`: a dungeon's way in for one in a dungeon.
    #[must_use]
    pub fn place(&self) -> (f64, f64) {
        self.way_in
            .unwrap_or_else(|| spot_in(self.cell, self.at.0, self.at.1))
    }
}

const fn m(
    name: &'static str,
    theme: Option<&'static str>,
    cell: u32,
    at: (f32, f32, f32),
    way_in: Option<(f64, f64)>,
    level: u16,
) -> Marker {
    Marker {
        name,
        theme,
        cell,
        at,
        way_in,
        level,
    }
}

/// The landblocks of Egg Orchard's other two dungeons, whose marker is the same one.
const EGG_ORCHARDS: [u32; 2] = [0x0064, 0x00C8];
const EGG_ORCHARD: u32 = 0x002B;

/// Every marker, ten to a group from A to J, each group in the order of its stamp's bits.
#[rustfmt::skip]
pub const MARKERS: [Marker; 100] = [
    m("Holtburg", NONE, 0xA9B4_0022, (112.2, 46.4, 94.0), None, 8),
    m("Olthoi North", CLIMBER, 0xC7B4_0006, (23.5, 120.5, 551.5), None, 50),
    m("Obsidian Span", NONE, 0xB3AA_001E, (84.6, 131.0, 77.6), None, 15),
    m("Mountain near Fort Tethana", CLIMBER, 0x2683_0024, (96.0, 84.1, 532.0), None, 100),
    m("South Osteth Peak", CLIMBER, 0xD43E_0009, (45.9, 10.6, 520.0), None, 80),
    m("Lake Lithanen", NONE, 0x5EB8_0001, (1.0, 8.6, -0.1), None, 80),
    m("Mount Esper Crater Rim", CLIMBER, 0x92D1_001F, (72.3, 167.3, 669.9), None, 80),
    m("Dryreach", NONE, 0xDA75_0035, (154.6, 97.9, 18.0), None, 80),
    m("Linvak Tukal", CLIMBER, 0xA21D_002B, (121.8, 52.1, 560.0), None, 100),
    m("Withered Atoll", NONE, 0x1C14_0021, (97.4, 22.4, 56.0), None, 160),
    m("Plateau Village Tower", NONE, 0x4BB2_0032, (158.0, 33.0, 255.2), None, 80),
    m("Izji Qo's Temple", NONE, 0x356F_0034, (156.0, 84.0, 45.1), None, 115),
    m("Slaughterhouse", NONE, 0x1B7F_0006, (9.5, 135.0, 95.2), None, 100),
    m("Saadia's Retreat", NONE, 0xDF3C_000C, (46.7, 93.7, 29.9), None, 50),
    m("Olthoi Brood Hive", NONE, 0xCAC0_000A, (38.8, 35.7, 8.8), None, 115),
    m("South Direlands Crater", NONE, 0x421D_0027, (117.8, 165.0, 32.0), None, 100),
    m("Tusker Gauntlet", NONE, 0xEB73_0011, (68.1, 1.4, 121.0), None, 135),
    m("Auroch Herd", NONE, 0xAE8D_0037, (162.7, 147.7, 39.9), None, 60),
    m("Stable Rift", NONE, 0xBE89_003B, (182.5, 60.9, 68.1), None, 15),
    m("South Tumerok Vanguard Outpost", NONE, 0x9146_0004, (0.7, 94.8, 19.7), None, 50),
    m("Camp of the Latzimestal", NONE, 0xF317_003E, (177.6, 125.3, 152.4), None, 100),
    m("Banderling Castle", NONE, 0x7CD2_0108, (109.3, 27.7, 164.8), None, 15),
    m("Al-Jalima Petroglyph", NONE, 0x8388_0001, (1.5, 8.2, 111.8), None, 60),
    m("Festival Stone of Gloaming", PARTY, 0x277A_0040, (190.8, 179.9, 380.0), None, 100),
    m("Festival Stone of Seedsow", PARTY, 0xB980_002A, (134.6, 43.8, 63.6), None, 15),
    m("Festival Stone of Thistledown", PARTY, 0xB5A2_0040, (191.2, 180.7, 44.0), None, 8),
    m("Festival Stone of Coldeve", PARTY, 0xBC17_003E, (177.8, 134.4, 173.2), None, 80),
    m("Festival Stone of Morntide", PARTY, 0xE13D_0029, (127.9, 14.4, 156.8), None, 50),
    m("Empyrean Landmark", NONE, 0xCC97_002A, (124.9, 45.0, 20.0), None, 50),
    m("Bluespire", NONE, 0x1DB1_0030, (142.4, 190.4, 0.0), None, 60),
    m("Vaeshok's Cave", NONE, 0xCAEC_0009, (41.7, 10.8, 98.7), None, 200),
    m("Northwatch Castle", NONE, 0x9EE5_0002, (4.4, 46.9, 74.0), None, 220),
    m("Mukkir-Infested Black Spear Temple", NONE, 0x2B50_002F, (120.6, 144.8, 17.5), None, 160),
    m("Shadow-Infested Black Spear Temple", NONE, 0xF41F_0034, (154.1, 75.6, -0.1), None, 100),
    m("Ruschk-Infested Black Spear Temple", NONE, 0x5BDB_0038, (167.0, 190.8, 190.1), None, 115),
    m("Marae Lassel", NONE, 0x21C5_0039, (190.2, 1.6, 81.3), None, 100),
    m("Tusker Island Drop", NONE, 0xF682_001E, (77.3, 140.6, 54.1), None, 80),
    m("Moarsmen Hideout", NONE, 0xEF28_0031, (152.8, 7.1, 22.0), None, 80),
    m("Kayna bint Iswas's Home", NONE, 0xAD7D_000C, (43.1, 89.6, 52.0), None, 50),
    m("Nanto North Outpost", NONE, 0xE542_002B, (120.8, 59.8, 62.0), None, 15),
    m("Shadow Breach Crater", CRATER, 0xC6A9_0008, (23.6, 168.4, 22.0), None, 50),
    m("Shadow March", CRATER, 0x2992_0025, (108.6, 117.8, 30.0), None, 135),
    m("Mount Esper Crater", CRATER, 0x8FD1_0010, (46.1, 170.1, 277.9), None, 80),
    m("Center of the Obsidian Plains", CRATER, 0x2F2F_002C, (126.5, 75.0, 2.0), None, 115),
    m("Caul Crater", CRATER, 0x0808_0040, (191.0, 191.0, 14.2), None, 160),
    m("Tenkarrdun", NONE, 0xB9EF_001F, (89.8, 157.5, 103.5), None, 100),
    m("Freebooter Keep", NONE, 0xF92F_0032, (145.4, 26.7, 50.0), None, 220),
    m("Beach Fort", NONE, 0x42DE_000B, (31.8, 64.2, 0.0), None, 100),
    m("Malignant Tabernacle", NONE, 0x4562_0034, (167.1, 95.3, 39.9), None, 100),
    m("Farmer's Hut near Dryreach", NONE, 0xD97D_0016, (54.6, 136.9, 20.0), None, 80),
    m("Moarsman City", NONE, 0x3D0B_001C, (84.0, 83.9, 43.3), None, 220),
    m("Former Essence Location", NONE, 0xAA4F_0025, (111.4, 110.0, 38.1), None, 60),
    m("Asheron's Castle", NONE, 0xD599_011F, (177.2, 185.9, 384.0), None, 0),
    m("North Fork Dam", NONE, 0x20BF_0004, (20.7, 88.7, 63.6), None, 100),
    m("Thrungus Hole", NONE, 0x49F5_002A, (128.5, 28.9, 100.0), None, 185),
    m("Augmentation Realm Upper Level", NONE, 0x44F6_0022, (115.9, 26.4, 354.7), None, 185),
    m("Ulgrim's Island", NONE, 0x7109_001F, (94.0, 165.9, 2.0), None, 115),
    m("Blackmire Shadow Spire Crater", NONE, 0xBF5E_0009, (45.6, 13.3, 5.9), None, 15),
    m("Stone Pillars", NONE, 0x2A17_0029, (136.7, 23.0, 23.5), None, 100),
    m("Cactus Stand", NONE, 0x8B64_0024, (101.9, 83.7, 14.0), None, 20),
    m("Empty Paradox Olthoi Cave", NONE, 0xC7B7_03E2, (33.5, 25.3, 156.4), None, 185),
    m("Crystalline Crag", NONE, 0x3365_001B, (72.1, 48.2, 52.1), None, 100),
    m("Fallen Shadow Spire", NONE, 0xBB9B_001D, (95.0, 117.5, 0.0), None, 15),
    m("Ruschk Ice Tower", NONE, 0xC3F7_002F, (136.7, 156.8, 34.3), None, 200),
    m("Crystalline Portal", SPELUNKER, 0x8803_0119, (17.9, -182.1, -27.8), Some((-17.0, -61.3)), 115),
    m("Nightmare Gate", SPELUNKER, 0x00F1_012D, (93.7, -146.3, -72.0), Some((-89.7, -93.3)), 160),
    m("The Pit", SPELUNKER, 0x01A3_012B, (63.7, -63.7, -108.0), Some((64.4, -23.4)), 100),
    m("Deeper Catacombs", SPELUNKER, 0x574D_0107, (10.0, -46.4, -6.0), Some((59.9, 71.2)), 115),
    m("Eater Pit", SPELUNKER, 0x001F_0131, (152.5, -22.4, -45.5), Some((88.8, -72.7)), 60),
    m("Chakron Gate", NONE, 0x313D_000D, (29.4, 117.9, 206.4), None, 115),
    m("Point Tremblant", NONE, 0x84F8_0008, (0.4, 191.5, 6.0), None, 100),
    m("Gotrok Camp", NONE, 0xA911_0039, (191.2, 1.0, 111.9), None, 80),
    m("Underground City", NONE, 0xC29A_003A, (180.8, 37.3, 68.7), None, 15),
    m("Ruschk Iceberg", NONE, 0x34F7_001F, (87.0, 156.6, 34.4), None, 115),
    m("Archmage's House near Sawato", NONE, 0xC75F_001C, (80.8, 87.7, 6.0), None, 30),
    m("Small Empyrean Vault", NONE, 0x22E3_0040, (191.2, 191.2, 79.9), None, 60),
    m("Forger's Hideout", NONE, 0x2B20_001C, (80.1, 74.9, 200.0), None, 160),
    m("Assassin's Roost", NONE, 0x4823_0023, (118.9, 49.0, 32.0), None, 100),
    m("Western Power Forge", NONE, 0x4864_0029, (143.2, 0.7, 0.0), None, 100),
    m("Olthoi Chasm", NONE, 0xB780_0013, (58.1, 68.9, 24.0), None, 15),
    m("Tou-Tou Lighthouse", SKY, 0xF85E_002C, (134.4, 81.6, 141.0), None, 240),
    m("Greenspire Lighthouse", SKY, 0x2BB5_0031, (151.7, 14.3, 99.0), None, 20),
    m("Western Aerlinthe Lighthouse", SKY, 0xB8E8_0028, (105.8, 182.5, 89.0), None, 100),
    m("East Direlands Lighthouse", SKY, 0x445F_0032, (158.3, 38.3, 131.0), None, 100),
    m("Western Xi Ru Lighthouse", SKY, 0xEB0F_0037, (158.4, 158.3, 241.0), None, 100),
    m("Karlun's Fort", NONE, 0x2AEE_003D, (168.6, 97.7, 64.1), None, 80),
    m("Peddler's Hut", NONE, 0x9DC2_002D, (125.4, 97.1, 27.9), None, 50),
    m("Teth Golem Mountain", NONE, 0x2573_0026, (96.5, 143.5, 157.7), None, 100),
    m("Tumerok Bunker", NONE, 0x2D15_002C, (132.4, 84.0, 60.0), None, 100),
    m("Northwest Point of the Direlands", NONE, 0x1396_0024, (119.2, 77.2, -0.1), None, 115),
    m("Inner Sea Gear Knight Invasion Area", NONE, 0x8851_0006, (12.0, 121.0, 1.9), None, 80),
    m("Egg Orchard", DAREDEVIL, 0x002B_010C, (25.1, -125.1, -60.0), Some((96.2, -48.1)), 185),
    m("Harbinger's Lair", DAREDEVIL, 0x0070_0101, (-3.9, -14.5, -36.0), Some((-12.9, 46.5)), 160),
    m("Aerbax's Platform", DAREDEVIL, 0x2F2F_002B, (120.2, 48.2, 146.0), None, 115),
    m("The Pit of Heretics", DAREDEVIL, 0x3A11_012B, (87.1, 116.4, -40.0), None, 185),
    m("Statue of Bael'Zharon", NONE, 0x050E_002B, (131.5, 71.7, 23.0), None, 160),
    m("White Rabbit's Cave", DAREDEVIL, 0x1246_0100, (128.8, 67.0, 46.8), None, 115),
    m("Mite Bunker", NONE, 0xCAAC_0003, (8.9, 62.2, 84.0), None, 50),
    m("Wisp Lake", NONE, 0x7FE7_002D, (126.8, 107.0, 32.6), None, 80),
    m("Empty Lifestone Brackets", NONE, 0x987C_0039, (181.7, 16.2, 20.0), None, 20),
];

/// A marker found that [`MARKERS`] doesn't have, by where the character stood.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unlisted {
    pub cell: u32,
    pub at: (f32, f32, f32),
    pub in_dungeon: bool,
}

impl Unlisted {
    /// Its place on the map; `None` in a dungeon.
    #[must_use]
    pub fn place(&self) -> Option<(f64, f64)> {
        (!self.in_dungeon).then(|| spot_in(self.cell, self.at.0, self.at.1))
    }
}

/// Where a spot is in metres over the whole world's grid of landblocks.
fn metres(cell: u32, at: (f32, f32, f32)) -> (f32, f32, f32) {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: 0 to 254.
    let block = |n: u32| (n & 0xFF) as f32 * 192.0;
    (block(cell >> 24) + at.0, block(cell >> 16) + at.1, at.2)
}

/// How far apart two spots are, in metres.
fn apart(a: (f32, f32, f32), b: (f32, f32, f32)) -> f32 {
    pyreal_primitives::Vec3::new(a.0 - b.0, a.1 - b.1, a.2 - b.2).magnitude()
}

/// The marker of [`MARKERS`] within reach of `at` in `cell`, by its index.
fn marker_at(cell: u32, at: (f32, f32, f32)) -> Option<usize> {
    let cell = if EGG_ORCHARDS.contains(&(cell >> 16)) {
        (EGG_ORCHARD << 16) | (cell & 0xFFFF)
    } else {
        cell
    };
    let here = metres(cell, at);
    MARKERS
        .iter()
        .enumerate()
        .map(|(i, m)| (i, apart(here, metres(m.cell, m.at))))
        .filter(|(_, d)| *d <= REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The markers one character has found.
#[derive(Debug, Default)]
pub struct Exploration {
    /// The finds of each group, a bit each.
    found: [u16; GROUPS],
    pub unlisted: Vec<Unlisted>,
    /// How many the world last said the character has found; 0 when it has not said.
    pub total: u32,
    /// Sean's rewards given, a bit for each ten; `None` when the world has not said.
    rewards: Option<u32>,
    /// The character has talked to Sean; `None` when the world has not said.
    pub met_sean: Option<bool>,
    /// The stamps as last taken from the world's quests: one is taken again when it changes, so
    /// an older answer never undoes a marker used since.
    group_stamps: [Option<u32>; GROUPS],
    total_stamp: Option<u32>,
    rewards_stamp: Option<u32>,
    path: Option<PathBuf>,
    /// The world, character and object id the finds are for.
    loaded_for: Option<(String, u32)>,
    dirty: bool,
    /// Where the markers found stand ([`Self::awake`]), made again when a find is `stale` to it.
    awake: Vec<AwakePlace>,
    stale: bool,
    /// The character the finds are for is in the world.
    playing: bool,
    /// The markers used in this session, by index, and how many of `unlisted` were not.
    used: Vec<usize>,
    unlisted_before: usize,
}

/// The file, in the settings folder, a character's finds are kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-exploration-{}-{}.txt", safe(address), safe(name))
}

/// Whether a world has the markers: the End of Retail ones do, and those before 2009 don't.
#[must_use]
pub fn has_markers(state: &GameState) -> bool {
    state.era_id == pyreal_primitives::EraId::Eor && !state.wire_1999
}

impl Exploration {
    /// Read the finds kept for the character on its world in `dir`, once per character. A new
    /// character of an old one's name starts with none.
    pub fn load_for(&mut self, dir: Option<&Path>, state: &GameState) {
        let Some(id) = state.player_id.filter(|_| !state.name.is_empty()) else {
            return;
        };
        let key = (format!("{}|{}", state.address, state.name), id.0);
        if self.loaded_for.as_ref() == Some(&key) {
            return;
        }
        self.save();
        *self = Self {
            path: dir.map(|d| d.join(file_name(&state.address, &state.name))),
            ..Self::default()
        };
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok());
        if let Some(text) = text {
            self.read(&text, id.0);
        }
        self.unlisted_before = self.unlisted.len();
        self.stale = true;
        self.loaded_for = Some(key);
    }

    /// Take the finds of character `id` from a file's `text`; a line it cannot read is passed
    /// over, and another character's file whole.
    fn read(&mut self, text: &str, id: u32) {
        let mut lines = text.lines().map(|l| l.split('\t').collect::<Vec<_>>());
        let whose = lines.next();
        if whose.as_deref() != Some(&["character", id.to_string().as_str()]) {
            return;
        }
        for line in lines {
            match line.as_slice() {
                ["found", group, bits] => {
                    if let (Some(g), Ok(bits)) = (group_of(group), bits.parse()) {
                        self.found[g] = bits;
                    }
                }
                ["total", n] => self.total = n.parse().unwrap_or(0),
                ["unlisted", cell, x, y, z, dungeon] => {
                    if let (Ok(cell), Ok(x), Ok(y), Ok(z)) =
                        (cell.parse(), x.parse(), y.parse(), z.parse())
                    {
                        self.unlisted.push(Unlisted {
                            cell,
                            at: (x, y, z),
                            in_dungeon: *dungeon == "dungeon",
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Write the finds, when anything changed.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let (Some(path), Some((_, id))) = (&self.path, &self.loaded_for) else {
            return;
        };
        let mut text = format!("character\t{id}\ntotal\t{}\n", self.total);
        for (letter, bits) in ('A'..).zip(self.found) {
            text.push_str(&format!("found\t{letter}\t{bits}\n"));
        }
        for u in &self.unlisted {
            let (x, y, z) = u.at;
            let place = if u.in_dungeon { "dungeon" } else { "land" };
            text.push_str(&format!("unlisted\t{}\t{x}\t{y}\t{z}\t{place}\n", u.cell));
        }
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text));
        if let Err(e) = written {
            tracing::warn!("the exploration markers found were not kept: {e}");
        }
    }

    /// Follow a frame: the stamps among the world's quests, then its lines about markers.
    pub fn follow(&mut self, state: &GameState) {
        self.playing = self.loaded_for.as_ref().is_some_and(|(key, id)| {
            state.player_id.is_some_and(|p| p.0 == *id)
                && key.split_once('|') == Some((state.address.as_str(), state.name.as_str()))
        });
        if state.player_id.is_none() || self.loaded_for.is_none() {
            return;
        }
        self.take_stamps(&state.journal);
        // The world's own lines are broadcasts; no player's words come as one.
        for line in &state.new_chat {
            if line.chat_type == 0 {
                self.hear(&line.text, state);
            } else if let Some(said) = line.text.strip_prefix(SEAN_SAYS) {
                self.met_sean = Some(true);
                self.rewarded(said);
            }
        }
        self.save();
        if std::mem::take(&mut self.stale) {
            self.awake = self.places();
        }
    }

    fn take_stamps(&mut self, journal: &pyreal_client_contract::journal::JournalView) {
        if !journal.quests_known {
            return;
        }
        let mut met = false;
        for q in &journal.quests {
            let name = q.name.to_ascii_lowercase();
            let new = |last: &mut Option<u32>| last.replace(q.solves) != Some(q.solves);
            if let Some(g) = name.strip_prefix(GROUP_STAMP).and_then(group_of) {
                if new(&mut self.group_stamps[g]) {
                    let bits = u16::try_from(q.solves & 0x3FF).unwrap_or(0);
                    self.dirty |= self.found[g] != bits;
                    self.stale |= self.found[g] != bits;
                    self.found[g] = bits;
                }
            } else if name == TOTAL_STAMP {
                if new(&mut self.total_stamp) {
                    self.count(q.solves);
                }
            } else if name == REWARDS_STAMP {
                if new(&mut self.rewards_stamp) {
                    self.rewards = Some(q.solves);
                }
            } else if name == SEAN_STAMP {
                met = true;
            }
        }
        // Talking to him later in the session is heard, not read.
        if met || (journal.quests_read.is_some() && self.met_sean.is_none()) {
            self.met_sean = Some(met);
        }
        // Rewards not among quests that were read are rewards not given.
        if met && self.rewards.is_none() {
            self.rewards = Some(0);
        }
    }

    fn count(&mut self, total: u32) {
        self.dirty |= self.total != total;
        self.total = total;
    }

    /// A line of the world's: a marker used where the character stands, or the total.
    fn hear(&mut self, text: &str, state: &GameState) {
        let text = text.trim();
        if text == DISCOVERED || text == ALREADY {
            self.met_sean = Some(true);
            if let (Some(cell), Some(at)) = (state.cell, state.local) {
                self.used_at(cell, at, state.in_dungeon);
            }
        } else if let Some(rest) = text.strip_prefix(TOTAL) {
            let words = [
                " of the Exploration Markers.",
                " out of 100 Exploration Markers.",
            ];
            let n = words
                .iter()
                .find_map(|w| rest.strip_suffix(w)?.parse().ok());
            if let Some(n) = n {
                self.count(n);
            }
        }
    }

    /// A marker was used by the character standing at `at` in `cell`.
    fn used_at(&mut self, cell: u32, at: (f32, f32, f32), in_dungeon: bool) {
        if let Some(i) = marker_at(cell, at) {
            let bit = 1 << (i % GROUPS);
            self.dirty |= self.found[i / GROUPS] & bit == 0;
            self.found[i / GROUPS] |= bit;
            if !self.used.contains(&i) {
                self.used.push(i);
                self.stale = true;
            }
            return;
        }
        let here = metres(cell, at);
        if !self
            .unlisted
            .iter()
            .any(|u| apart(here, metres(u.cell, u.at)) <= REACH)
        {
            self.unlisted.push(Unlisted {
                cell,
                at,
                in_dungeon,
            });
            self.dirty = true;
            self.stale = true;
        }
    }

    /// Sean's words on giving a reward: "You've found 20 Exploration Markers!".
    fn rewarded(&mut self, said: &str) {
        let Some(rest) = said
            .split_once("Congratulations!")
            .map(|(_, rest)| rest)
            .filter(|r| r.contains("Exploration Markers!"))
        else {
            return;
        };
        let n = rest.split(' ').find_map(|w| w.parse::<u32>().ok());
        if let Some(tier) = n
            .filter(|n| n % REWARD_EVERY == 0)
            .and_then(|n| (n / REWARD_EVERY).checked_sub(1))
            .filter(|t| *t < 10)
        {
            self.rewards = Some(self.rewards.unwrap_or(0) | (1 << tier));
        }
    }

    /// Where the markers found stand, which the world draws glowing, those used in this session
    /// fresh; none while the character they are for is not in the world.
    #[must_use]
    pub fn awake(&self) -> &[AwakePlace] {
        if self.playing {
            &self.awake
        } else {
            &[]
        }
    }

    /// The character left the world.
    pub fn left_world(&mut self) {
        self.playing = false;
    }

    fn places(&self) -> Vec<AwakePlace> {
        let mut out = Vec::new();
        for (i, m) in MARKERS
            .iter()
            .enumerate()
            .filter(|(i, _)| self.is_found(*i))
        {
            let own = [m.cell >> 16];
            let same: &[u32] = if own[0] == EGG_ORCHARD {
                &EGG_ORCHARDS
            } else {
                &[]
            };
            out.extend(own.iter().chain(same).map(|block| AwakePlace {
                cell: (block << 16) | (m.cell & 0xFFFF),
                at: m.at,
                fresh: self.used.contains(&i),
            }));
        }
        out.extend(self.unlisted.iter().enumerate().map(|(k, u)| AwakePlace {
            cell: u.cell,
            at: u.at,
            fresh: k >= self.unlisted_before,
        }));
        out
    }

    /// Whether marker `i` of [`MARKERS`] is found.
    #[must_use]
    pub fn is_found(&self, i: usize) -> bool {
        self.found
            .get(i / GROUPS)
            .is_some_and(|bits| bits & (1 << (i % GROUPS)) != 0)
    }

    /// How many of [`MARKERS`] are found.
    #[must_use]
    pub fn found_count(&self) -> u32 {
        self.found.iter().map(|b| b.count_ones()).sum()
    }

    /// How many finds the world counts that are not known here by place.
    #[must_use]
    pub fn unknown(&self) -> u32 {
        let known = self.found_count() + u32::try_from(self.unlisted.len()).unwrap_or(0);
        self.total.saturating_sub(known)
    }

    /// The finds towards Sean's rewards: the world's own count, or those known here when more.
    #[must_use]
    pub fn towards_rewards(&self) -> u32 {
        self.total.max(self.found_count())
    }

    /// Whether Sean has a reward to give for finds made already; false when the world has not
    /// said which he gave.
    #[must_use]
    pub fn reward_waits(&self) -> bool {
        let earned = (self.towards_rewards() / REWARD_EVERY).min(10);
        self.rewards
            .is_some_and(|given| (0..earned).any(|t| given & (1 << t) == 0))
    }
}

/// A group's place by its letter, in either case.
fn group_of(letter: &str) -> Option<usize> {
    let [b] = letter.as_bytes() else { return None };
    let g = usize::from(b.to_ascii_lowercase().checked_sub(b'a')?);
    (g < GROUPS).then_some(g)
}
