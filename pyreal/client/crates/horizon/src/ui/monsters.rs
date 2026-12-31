//! The observed monsters, for the Journal's Spawns tab: every creature the player can attack
//! that comes within radar range, with where it was seen, the kills and the experience they gave,
//! the loot on its corpses, and the damage both ways by type.
//!
//! Kept per world and character in a small file in the settings folder ([`file_name`]), saved as
//! it changes. A world may turn the tab off (`monsters`); nothing is recorded then.
//!
//! Hits are read from the combat lines the floating combat numbers read. The game merges slash,
//! pierce and bludgeon into its physical damage, so the finer type is read again from the verb or
//! the damage word the line gives ([`damage_kind`]).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use pyreal_primitives::ObjectId;
use serde::{Deserialize, Serialize};

use crate::ui::combat_numbers::{self, Element, Over, Shown, Side};
use crate::ui::game::{BlipKind, GameState};
use crate::ui::spawns::{self, Area, GroundItems};

/// The world policy's key for the tab.
pub const FEATURE: &str = "monsters";

/// The places kept for each monster.
pub const PLACES_KEPT: usize = 10;

/// How near, in map coordinates, a sighting is to a kept place to count as that place.
pub const SAME_PLACE: f32 = 0.3;

/// The longest fight, in seconds, from the first blow to the kill, that counts towards the time
/// to kill.
pub const FIGHT_SECONDS: f64 = 120.0;

/// The corpses remembered as already counted.
const CORPSES_REMEMBERED: usize = 64;

/// How often, in seconds, changes are written.
const SAVE_SECONDS: f64 = 30.0;

/// How often, in seconds, a monster in sight is placed in its spawn regions.
const SAMPLE_SECONDS: f64 = 5.0;

/// A damage type as the Spawns tab counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Slash,
    Pierce,
    Bludgeon,
    /// A physical blow whose line names no finer type.
    Physical,
    Fire,
    Cold,
    Acid,
    Lightning,
    Nether,
    /// Health drained by life magic.
    Drain,
}

impl Kind {
    /// Its name in the tab.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slash => "Slash",
            Self::Pierce => "Pierce",
            Self::Bludgeon => "Bludgeon",
            Self::Physical => "Physical",
            Self::Fire => "Fire",
            Self::Cold => "Cold",
            Self::Acid => "Acid",
            Self::Lightning => "Lightning",
            Self::Nether => "Nether",
            Self::Drain => "Drain",
        }
    }

    /// The colour of its bar: the combat numbers' colour for its type.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::Slash | Self::Pierce | Self::Bludgeon | Self::Physical => 0xFFFF_FFFF,
            Self::Fire => 0xFFFF_8A1E,
            Self::Cold => 0xFF5C_CCFF,
            Self::Acid => 0xFF9C_E62E,
            Self::Lightning => 0xFFB0_9CFF,
            Self::Nether => 0xFFC2_6CFF,
            Self::Drain => 0xFFFF_6E96,
        }
    }

    fn physical(self) -> bool {
        matches!(
            self,
            Self::Slash | Self::Pierce | Self::Bludgeon | Self::Physical
        )
    }
}

/// The type of a hit's damage, finer than [`Element`]: slash, pierce and bludgeon told apart by
/// the line's damage word or verb.
#[must_use]
pub fn damage_kind(element: Element, text: &str) -> Kind {
    match element {
        Element::Fire => Kind::Fire,
        Element::Cold => Kind::Cold,
        Element::Acid => Kind::Acid,
        Element::Electric => Kind::Lightning,
        Element::Nether => Kind::Nether,
        Element::Health | Element::Stamina | Element::Mana => Kind::Drain,
        Element::Physical => physical_kind(text),
    }
}

/// Slash, pierce or bludgeon, from "points of slashing damage" or from the verb.
fn physical_kind(text: &str) -> Kind {
    use pyreal_client_model::combat::{combat_hit_adjectives, damage_type as dt};
    for (word, kind) in [
        ("slashing", Kind::Slash),
        ("piercing", Kind::Pierce),
        ("bludgeoning", Kind::Bludgeon),
    ] {
        if text.contains(&format!(" of {word}")) {
            return kind;
        }
    }
    for (t, kind) in [
        (dt::SLASH, Kind::Slash),
        (dt::PIERCE, Kind::Pierce),
        (dt::BLUDGEON, Kind::Bludgeon),
    ] {
        let named = [0.05, 0.2, 0.4, 0.9].iter().any(|p| {
            let (one, many) = combat_hit_adjectives(t, *p);
            text.split(' ').any(|w| w == one || w == many)
        });
        if named {
            return kind;
        }
    }
    Kind::Physical
}

/// A monster's name as the list keys it: a leading "the" taken off.
#[must_use]
pub fn plain_name(name: &str) -> &str {
    let name = name.trim();
    ["the ", "The "]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or(name)
}

/// A place a monster was seen: map coordinates (north and east positive), or a dungeon by its
/// landblock with where the player was last outdoors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub ns: f32,
    pub ew: f32,
    #[serde(default)]
    pub dungeon: Option<u16>,
    pub times: u32,
    pub last: u64,
}

/// One kind of item found on a monster's corpses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loot {
    pub name: String,
    /// How many, stacks counted whole.
    pub found: u64,
    /// The corpses that held it.
    pub corpses: u32,
}

/// The last corpse opened: when, where, and what it held.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastCorpse {
    pub at: u64,
    pub place: Option<(f32, f32)>,
    pub items: Vec<(String, u64)>,
}

/// Hits of one type: how many, their total and the highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub kind: Kind,
    pub hits: u32,
    pub total: u64,
    pub highest: u32,
}

/// Everything known of one monster.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Monster {
    pub name: String,
    pub first_seen: u64,
    pub last_seen: u64,
    pub seen: u32,
    pub places: Vec<Place>,
    pub kills: u32,
    pub paid_kills: u32,
    pub kill_xp: u64,
    pub kill_seconds: f64,
    pub timed_kills: u32,
    pub corpses: u32,
    pub pyreals: u64,
    pub pyreal_corpses: u32,
    pub most_pyreals: u64,
    pub loot: Vec<Loot>,
    pub last_corpse: Option<LastCorpse>,
    /// The player's hits on it, and its hits on the player.
    pub dealt: Vec<Tally>,
    pub taken: Vec<Tally>,
    /// Blows and spells that landed or missed, both ways.
    pub your_blows: u32,
    pub it_evaded: u32,
    pub it_resisted: u32,
    pub its_blows: u32,
    pub you_evaded: u32,
    pub you_resisted: u32,
    /// Where it was seen outdoors, for the map's spawn regions.
    pub regions: Vec<Area>,
}

impl Monster {
    /// Experience per kill, from the kills whose experience came.
    #[must_use]
    pub fn xp_per_kill(&self) -> Option<u64> {
        (self.paid_kills > 0).then(|| self.kill_xp / u64::from(self.paid_kills))
    }

    /// The average seconds from first blow to kill.
    #[must_use]
    pub fn time_to_kill(&self) -> Option<f64> {
        (self.timed_kills > 0).then(|| self.kill_seconds / f64::from(self.timed_kills))
    }

    /// The share of the player's blows it evaded, and of its blows the player evaded.
    #[must_use]
    pub fn evaded(landed: u32, missed: u32) -> Option<u32> {
        let all = landed + missed;
        (all > 0).then(|| (missed * 100 + all / 2) / all)
    }

    /// The loot most often found, by corpses that held it.
    #[must_use]
    pub fn most_often(&self) -> Option<&Loot> {
        self.loot.iter().max_by_key(|l| (l.corpses, l.found))
    }

    fn tally(list: &mut Vec<Tally>, kind: Kind, n: u32) {
        if let Some(t) = list.iter_mut().find(|t| t.kind == kind) {
            t.hits += 1;
            t.total += u64::from(n);
            t.highest = t.highest.max(n);
        } else {
            list.push(Tally {
                kind,
                hits: 1,
                total: u64::from(n),
                highest: n,
            });
        }
        list.sort_by(|a, b| b.hits.cmp(&a.hits).then(a.kind.cmp(&b.kind)));
    }

    fn saw_at(&mut self, place: Place) {
        let near = self.places.iter_mut().find(|p| {
            p.dungeon == place.dungeon
                && (place.dungeon.is_some()
                    || ((p.ns - place.ns).abs() <= SAME_PLACE
                        && (p.ew - place.ew).abs() <= SAME_PLACE))
        });
        match near {
            Some(p) => {
                p.times += 1;
                p.last = place.last;
            }
            None => self.places.push(place),
        }
        self.places.sort_by_key(|p| std::cmp::Reverse(p.last));
        self.places.truncate(PLACES_KEPT);
    }
}

/// The corpse open in the loot window: its id, whose it is, and the items already counted.
#[derive(Debug)]
struct OpenCorpse {
    id: ObjectId,
    monster: String,
    counted: HashSet<ObjectId>,
    names: HashSet<String>,
}

/// The observed monsters of one character, and what is being followed this session.
#[derive(Debug, Default)]
pub struct Monsters {
    /// By name, lower case.
    pub by_name: BTreeMap<String, Monster>,
    /// The monsters on the radar this frame, by object.
    pub nearby: HashMap<ObjectId, String>,
    path: Option<PathBuf>,
    loaded_for: Option<String>,
    dirty: bool,
    saved_at: f64,
    /// When the player first struck each monster since its last kill.
    fights: HashMap<String, f64>,
    corpse: Option<OpenCorpse>,
    corpses_done: VecDeque<ObjectId>,
    last_outdoors: Option<(f32, f32)>,
    /// When each monster in sight was last placed in its regions.
    sampled: HashMap<ObjectId, f64>,
    /// The things found lying on the ground.
    pub ground: GroundItems,
    /// The monsters and things whose spawn regions the map shows.
    pub picks: spawns::Picks,
    /// Track Monster Locations is off: no place is noted where a monster is seen; the rest
    /// still is, and what was learned stays.
    pub places_off: bool,
}

/// The file, in the settings folder, a character's monsters are kept in.
#[must_use]
pub fn file_name(address: &str, name: &str) -> String {
    let safe = |t: &str| -> String {
        t.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect()
    };
    format!("horizon-monsters-{}-{}.json", safe(address), safe(name))
}

impl Monsters {
    /// Read the monsters kept for character `name` on the world at `address` in `dir`, once per
    /// character. With no folder, they last only while the client runs.
    pub fn load_for(&mut self, dir: Option<&Path>, address: &str, name: &str) {
        let key = format!("{address}|{name}");
        if name.is_empty() || self.loaded_for.as_deref() == Some(key.as_str()) {
            return;
        }
        self.save();
        let path = dir.map(|d| d.join(file_name(address, name)));
        let list: Vec<Monster> = path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut ground = GroundItems::default();
        ground.load(dir.map(|d| d.join(spawns::file_name(address, name))));
        let mut picks = spawns::Picks::default();
        picks.load(dir.map(|d| d.join(spawns::picks_file_name(address, name))));
        *self = Self {
            by_name: list
                .into_iter()
                .map(|m| (m.name.to_lowercase(), m))
                .collect(),
            path,
            loaded_for: Some(key),
            ground,
            picks,
            ..Self::default()
        };
    }

    /// Write the monsters, when anything changed.
    pub fn save(&mut self) {
        self.ground.save();
        self.picks.save();
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(path) = &self.path else {
            return;
        };
        let list: Vec<&Monster> = self.by_name.values().collect();
        let written = serde_json::to_string(&list)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                path.parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(path, text))
            });
        if let Err(e) = written {
            tracing::warn!("the observed monsters were not kept: {e}");
        }
    }

    /// Out of the world: what was followed is let go and the changes written.
    pub fn left_world(&mut self) {
        self.nearby.clear();
        self.fights.clear();
        self.corpse = None;
        self.sampled.clear();
        self.ground.left_world();
        self.save();
    }

    /// Forget the monster `name`, and the map's showing of its regions.
    pub fn forget(&mut self, name: &str) {
        self.picks.remove(name, false);
        if self.by_name.remove(&name.to_lowercase()).is_some() {
            self.dirty = true;
        }
    }

    /// RynthAi's Reset stats: every monster's kills, kill times and experience, and the blows and
    /// damage both ways, start again from nothing. Where each was met, its regions and its loot
    /// stay, and so do the monsters themselves.
    pub fn reset_stats(&mut self) {
        for m in self.by_name.values_mut() {
            m.kills = 0;
            m.paid_kills = 0;
            m.kill_xp = 0;
            m.kill_seconds = 0.0;
            m.timed_kills = 0;
            m.dealt.clear();
            m.taken.clear();
            m.your_blows = 0;
            m.it_evaded = 0;
            m.it_resisted = 0;
            m.its_blows = 0;
            m.you_evaded = 0;
            m.you_resisted = 0;
        }
        self.fights.clear();
        self.dirty = true;
    }

    fn entry(&mut self, name: &str, wall: u64) -> &mut Monster {
        let name = plain_name(name);
        self.dirty = true;
        self.by_name
            .entry(name.to_lowercase())
            .or_insert_with(|| Monster {
                name: name.to_owned(),
                first_seen: wall,
                last_seen: wall,
                ..Monster::default()
            })
    }

    /// `/ra mobwhere`'s answer for `name`: where the Spawns tab saw it, most often first.
    #[must_use]
    pub fn where_seen(&self, name: &str) -> String {
        let key = plain_name(name).to_lowercase();
        let Some(m) = self.by_name.get(&key).filter(|m| !m.places.is_empty()) else {
            let off = if self.places_off {
                " Track Monster Locations is off, so no places are noted."
            } else {
                ""
            };
            return format!("No places are noted for {} yet.{off}", plain_name(name));
        };
        let mut places = m.places.clone();
        places.sort_by_key(|p| std::cmp::Reverse(p.times));
        let coord = |v: f32, plus: char, minus: char| {
            format!("{:.1}{}", v.abs(), if v < 0.0 { minus } else { plus })
        };
        let at: Vec<String> = places
            .iter()
            .take(5)
            .map(|p| {
                let seen = if p.times == 1 {
                    "once".to_owned()
                } else {
                    format!("{} times", p.times)
                };
                match p.dungeon {
                    Some(d) => format!("in the dungeon {d:04X} ({seen})"),
                    None => format!(
                        "{}, {} ({seen})",
                        coord(p.ns, 'N', 'S'),
                        coord(p.ew, 'E', 'W')
                    ),
                }
            })
            .collect();
        let more = places.len().saturating_sub(5);
        let tail = if more > 0 {
            format!(", and {more} more in the Journal's Spawns tab")
        } else {
            String::new()
        };
        format!("{} was seen at {}{tail}.", m.name, at.join(", "))
    }

    fn known(&mut self, name: &str) -> Option<&mut Monster> {
        let m = self.by_name.get_mut(&plain_name(name).to_lowercase())?;
        self.dirty = true;
        Some(m)
    }

    /// Where the player stands now, as a place.
    fn here(&mut self, state: &GameState) -> Option<Place> {
        let (ns, ew) = state.coords?;
        let round = |v: f32| (v * 10.0).round() / 10.0;
        if state.in_dungeon {
            #[allow(clippy::cast_possible_truncation)]
            let block = state.cell.map(|c| (c >> 16) as u16);
            let (ns, ew) = self.last_outdoors.unwrap_or((round(ns), round(ew)));
            return Some(Place {
                ns,
                ew,
                dungeon: Some(block.unwrap_or(0)),
                times: 1,
                last: state.wall,
            });
        }
        self.last_outdoors = Some((round(ns), round(ew)));
        Some(Place {
            ns: round(ns),
            ew: round(ew),
            dungeon: None,
            times: 1,
            last: state.wall,
        })
    }

    /// Follow the world at `now`: the monsters on the radar, this frame's combat lines, the kills
    /// whose experience came (`paid`), and the corpse open.
    pub fn follow(&mut self, state: &GameState, now: f64, paid: &[(String, u64)]) {
        if !state.in_world {
            return;
        }
        let wall = state.wall;
        // The monsters on the radar: one newly in range is a sighting.
        let here = self.here(state);
        let mut nearby = HashMap::new();
        for b in state.blips.iter().filter(|b| b.kind == BlipKind::Creature) {
            if b.name.is_empty() {
                continue;
            }
            if !self.nearby.contains_key(&b.id) {
                let places_off = self.places_off;
                let m = self.entry(&b.name, wall);
                m.seen += 1;
                m.last_seen = wall;
                if let Some(p) = here.clone().filter(|_| !places_off) {
                    m.saw_at(p);
                }
            } else if let Some(m) = self.by_name.get_mut(&plain_name(&b.name).to_lowercase()) {
                m.last_seen = wall;
            }
            nearby.insert(b.id, plain_name(&b.name).to_owned());
        }
        self.nearby = nearby;
        self.follow_regions(state, now);
        // The combat lines.
        for line in combat_numbers::frame_lines(state) {
            if let Some(kill) = combat_numbers::killed(line.chat_type, &line.text) {
                let name = plain_name(&kill.name).to_owned();
                let began = self.fights.remove(&name.to_lowercase());
                let m = self.entry(&name, wall);
                m.kills += 1;
                m.last_seen = wall;
                if let Some(t) = began.filter(|t| now - t <= FIGHT_SECONDS) {
                    m.kill_seconds += now - t;
                    m.timed_kills += 1;
                }
                continue;
            }
            let Some(read) = combat_numbers::read(line.chat_type, &line.text) else {
                continue;
            };
            self.hit(&read.hit, read.by.as_ref(), &line.text, now);
        }
        for (name, xp) in paid {
            if let Some(m) = self.known(name) {
                m.paid_kills += 1;
                m.kill_xp += xp;
            }
        }
        self.follow_corpse(state, here.map(|p| (p.ns, p.ew)));
        if (self.dirty || self.ground.dirty || self.picks.dirty)
            && now - self.saved_at >= SAVE_SECONDS
        {
            self.saved_at = now;
            self.save();
        }
    }

    /// The monsters on the list and the things on the ground about the player, outdoors, for the
    /// map's spawn regions: a monster placed every few seconds while in sight, a thing once.
    fn follow_regions(&mut self, state: &GameState, now: f64) {
        let Some(at) = state.coords.filter(|_| !state.in_dungeon) else {
            self.sampled.clear();
            self.ground.follow(&[], state.wall);
            return;
        };
        let wall = state.wall;
        let mut sampled = HashMap::new();
        let mut things = Vec::new();
        for t in &state.targets {
            let spot = spawns::spot(at, state.heading, t.dx, t.dy);
            match t.kind {
                BlipKind::Creature if self.places_off => {}
                BlipKind::Creature => {
                    let last = self.sampled.get(&t.id).copied();
                    if let Some(l) = last.filter(|l| now - l < SAMPLE_SECONDS) {
                        sampled.insert(t.id, l);
                        continue;
                    }
                    let key = plain_name(&t.name).to_lowercase();
                    let Some(m) = self.by_name.get_mut(&key) else {
                        continue;
                    };
                    sampled.insert(t.id, now);
                    self.dirty |= spawns::record(&mut m.regions, spot, wall, last.is_none(), None);
                }
                BlipKind::Item => {
                    let bits = state.blip_bits.get(&t.id).copied().unwrap_or(0);
                    if bits & (spawns::STUCK | spawns::CORPSE) == 0
                        && !t.name.starts_with("Corpse of ")
                    {
                        things.push((t.id, t.name.as_str(), spot));
                    }
                }
                _ => {}
            }
        }
        self.sampled = sampled;
        self.ground.follow(&things, wall);
    }

    /// A hit, an evade or a resist between the player and a monster on the list.
    fn hit(&mut self, hit: &combat_numbers::Hit, by: Option<&Over>, text: &str, now: f64) {
        match (hit.side, &hit.over, by) {
            (Side::Outgoing, Over::Named(name), _) => {
                let name = plain_name(name).to_owned();
                if self.known(&name).is_none() {
                    return;
                }
                self.fights.entry(name.to_lowercase()).or_insert(now);
                let Some(m) = self.known(&name) else {
                    return;
                };
                match hit.shown {
                    Shown::Amount(n) => {
                        let kind = damage_kind(hit.element, text);
                        if kind.physical() {
                            m.your_blows += 1;
                        }
                        Monster::tally(&mut m.dealt, kind, n);
                    }
                    Shown::Evaded => m.it_evaded += 1,
                    Shown::Resisted => m.it_resisted += 1,
                    Shown::Killed | Shown::Proc(_) | Shown::Gained(..) => {}
                }
            }
            (Side::Incoming, Over::Player, Some(Over::Named(name))) => {
                let Some(m) = self.known(name) else {
                    return;
                };
                match hit.shown {
                    Shown::Amount(n) => {
                        let kind = damage_kind(hit.element, text);
                        if kind.physical() {
                            m.its_blows += 1;
                        }
                        Monster::tally(&mut m.taken, kind, n);
                    }
                    Shown::Evaded => m.you_evaded += 1,
                    Shown::Resisted => m.you_resisted += 1,
                    Shown::Killed | Shown::Proc(_) | Shown::Gained(..) => {}
                }
            }
            _ => {}
        }
    }

    /// The corpse open in the loot window: each item counted once, as it comes.
    fn follow_corpse(&mut self, state: &GameState, place: Option<(f32, f32)>) {
        let Some((id, name, items)) = &state.loot else {
            self.corpse = None;
            return;
        };
        let own = crate::ui::corpse::corpse_name(&state.name);
        let Some(monster) = name.strip_prefix("Corpse of ").filter(|_| *name != own) else {
            self.corpse = None;
            return;
        };
        let monster = plain_name(monster).to_owned();
        if self.corpse.as_ref().map(|c| c.id) != Some(*id) {
            if self.corpses_done.contains(id) {
                return;
            }
            self.corpses_done.push_back(*id);
            if self.corpses_done.len() > CORPSES_REMEMBERED {
                self.corpses_done.pop_front();
            }
            let m = self.entry(&monster, state.wall);
            m.corpses += 1;
            m.last_corpse = Some(LastCorpse {
                at: state.wall,
                place,
                items: Vec::new(),
            });
            self.corpse = Some(OpenCorpse {
                id: *id,
                monster: monster.clone(),
                counted: HashSet::new(),
                names: HashSet::new(),
            });
        }
        let Some(open) = self.corpse.as_mut() else {
            return;
        };
        let mut new: Vec<(String, u64, bool)> = Vec::new();
        for item in items {
            if !open.counted.insert(item.id) {
                continue;
            }
            let first = open.names.insert(item.name.clone());
            new.push((
                item.name.clone(),
                u64::from(item.stack.unwrap_or(1).max(1)),
                first,
            ));
        }
        if new.is_empty() {
            return;
        }
        let key = open.monster.to_lowercase();
        let Some(m) = self.by_name.get_mut(&key) else {
            return;
        };
        self.dirty = true;
        for (name, n, first) in new {
            if name == "Pyreal" || name == "Pyreals" {
                m.pyreals += n;
                if first {
                    m.pyreal_corpses += 1;
                }
                let corpse_coins = m
                    .last_corpse
                    .as_ref()
                    .and_then(|c| c.items.iter().find(|(i, _)| *i == "Pyreals"))
                    .map_or(0, |(_, c)| *c)
                    + n;
                m.most_pyreals = m.most_pyreals.max(corpse_coins);
            } else if let Some(l) = m.loot.iter_mut().find(|l| l.name == name) {
                l.found += n;
                l.corpses += u32::from(first);
            } else {
                m.loot.push(Loot {
                    name: name.clone(),
                    found: n,
                    corpses: 1,
                });
            }
            if let Some(c) = m.last_corpse.as_mut() {
                let shown = if name == "Pyreal" {
                    "Pyreals".to_owned()
                } else {
                    name
                };
                match c.items.iter_mut().find(|(i, _)| *i == shown) {
                    Some((_, c)) => *c += n,
                    None => c.items.push((shown, n)),
                }
            }
        }
        m.loot
            .sort_by(|a, b| b.corpses.cmp(&a.corpses).then(b.found.cmp(&a.found)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::game::{Blip, ChatLine, Item};

    fn world() -> GameState {
        GameState {
            in_world: true,
            name: "Tester".into(),
            coords: Some((40.83, 33.52)),
            wall: 1_000,
            ..GameState::default()
        }
    }

    fn prowler(id: u32) -> Blip {
        Blip {
            id: ObjectId(id),
            dx: 0.0,
            dy: 0.0,
            kind: BlipKind::Creature,
            colour: 0,
            shape: 0,
            name: "Drudge Prowler".into(),
        }
    }

    fn line(text: &str) -> ChatLine {
        ChatLine {
            chat_type: 0,
            text: text.into(),
            window: 0,
        }
    }

    #[test]
    fn a_monster_coming_into_range_is_seen_once_and_its_place_kept() {
        let mut m = Monsters::default();
        let mut s = world();
        s.blips = vec![prowler(1)];
        m.follow(&s, 0.0, &[]);
        m.follow(&s, 1.0, &[]);
        s.blips.push(prowler(2));
        s.coords = Some((45.0, 33.5));
        m.follow(&s, 2.0, &[]);
        let p = &m.by_name["drudge prowler"];
        assert_eq!(p.seen, 2);
        assert_eq!(p.places.len(), 2, "two places far apart");
        assert!(p
            .places
            .iter()
            .any(|pl| (pl.ns - 40.8).abs() < 1e-4 && pl.times == 1));
    }

    #[test]
    fn with_track_monster_locations_off_a_sighting_counts_but_notes_no_place() {
        let mut m = Monsters::default();
        let mut s = world();
        s.blips = vec![prowler(1)];
        m.follow(&s, 0.0, &[]);
        assert_eq!(
            m.where_seen("Drudge Prowler"),
            "Drudge Prowler was seen at 40.8N, 33.5E (once)."
        );
        m.places_off = true;
        s.blips.push(prowler(2));
        s.coords = Some((45.0, 33.5));
        m.follow(&s, 1.0, &[]);
        let p = &m.by_name["drudge prowler"];
        assert_eq!((p.seen, p.places.len()), (2, 1));
        assert_eq!(
            m.where_seen("Mosswart"),
            "No places are noted for Mosswart yet. Track Monster Locations is off, so no places \
             are noted."
        );
    }

    #[test]
    fn kills_hits_and_experience_count_for_a_monster_on_the_list() {
        let mut m = Monsters::default();
        let mut s = world();
        s.blips = vec![prowler(1)];
        m.follow(&s, 0.0, &[]);
        s.new_chat = vec![
            line("You slash Drudge Prowler for 14 points of slashing damage."),
            line("Drudge Prowler evaded your attack."),
            line("Drudge Prowler bashes your arm for 6 points of bludgeoning damage."),
        ];
        m.follow(&s, 10.0, &[]);
        s.new_chat = vec![line("You killed Drudge Prowler!")];
        m.follow(&s, 14.0, &[("Drudge Prowler".into(), 1_000)]);
        let p = &m.by_name["drudge prowler"];
        assert_eq!(p.kills, 1);
        assert_eq!(p.xp_per_kill(), Some(1_000));
        assert_eq!(p.time_to_kill(), Some(4.0));
        assert_eq!(p.dealt[0].kind, Kind::Slash);
        assert_eq!((p.your_blows, p.it_evaded), (1, 1));
        assert_eq!(Monster::evaded(p.your_blows, p.it_evaded), Some(50));
        assert_eq!(
            p.taken.first().map(|t| (t.kind, t.highest)),
            Some((Kind::Bludgeon, 6))
        );
    }

    #[test]
    fn a_corpse_s_loot_counts_once_and_the_player_s_own_corpse_not_at_all() {
        let mut m = Monsters::default();
        let mut s = world();
        let item = |id: u32, name: &str, stack: Option<u32>| Item {
            id: ObjectId(id),
            name: name.into(),
            stack,
            ..Item::default()
        };
        s.loot = Some((
            ObjectId(50),
            "Corpse of Drudge Prowler".into(),
            vec![
                item(51, "Pyreals", Some(41)),
                item(52, "Peppermint Stick", None),
            ],
        ));
        m.follow(&s, 0.0, &[]);
        m.follow(&s, 1.0, &[]);
        // Closed and opened again: the same corpse is not counted twice.
        s.loot = None;
        m.follow(&s, 2.0, &[]);
        s.loot = Some((
            ObjectId(50),
            "Corpse of Drudge Prowler".into(),
            vec![item(51, "Pyreals", Some(41))],
        ));
        m.follow(&s, 3.0, &[]);
        let p = &m.by_name["drudge prowler"];
        assert_eq!((p.corpses, p.pyreals, p.pyreal_corpses), (1, 41, 1));
        assert_eq!(p.loot.len(), 1);
        assert_eq!(p.loot[0].corpses, 1);
        assert_eq!(
            p.last_corpse.as_ref().map(|c| c.items.clone()),
            Some(vec![("Pyreals".into(), 41), ("Peppermint Stick".into(), 1)])
        );
        s.loot = Some((
            ObjectId(60),
            "Corpse of Tester".into(),
            vec![item(61, "Pyreals", Some(9))],
        ));
        m.follow(&s, 4.0, &[]);
        assert!(!m.by_name.contains_key("tester"));
    }

    #[test]
    fn the_list_is_kept_and_read_back_for_the_same_character() {
        let dir = std::env::temp_dir().join(format!("pyreal-monsters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut m = Monsters::default();
        m.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
        let mut s = world();
        s.blips = vec![prowler(1)];
        m.follow(&s, 0.0, &[]);
        m.left_world();
        let mut again = Monsters::default();
        again.load_for(Some(&dir), "127.0.0.1:9000", "Tester");
        assert_eq!(again.by_name["drudge prowler"].seen, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn physical_damage_is_told_apart_by_its_word_or_verb() {
        assert_eq!(
            damage_kind(
                Element::Physical,
                "You stab Drudge for 3 points of piercing damage."
            ),
            Kind::Pierce
        );
        assert_eq!(damage_kind(Element::Fire, "whatever"), Kind::Fire);
        assert_eq!(plain_name("the Drudge Prowler"), "Drudge Prowler");
    }
}
