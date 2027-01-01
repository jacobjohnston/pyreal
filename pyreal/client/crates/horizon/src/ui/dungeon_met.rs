//! What the player has come across in the dungeons of a world whose contents no list built in has:
//! the portals, people and chests the server has shown, kept for that world and marked on the
//! dungeon maps as the lists' marks are. One that is gone when the player is back beside it is
//! forgotten.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use pyreal_primitives::num::math::hypotf;

use super::awareness::{self as aw, Mark};
use super::dungeon::{spot_of, Floors};
use super::dungeon_marks::{self, Kind, Place};
use super::game::GameState;

/// Seconds between looks, before the file is written, and before what isn't there is forgotten.
const EVERY: f64 = 0.5;
const SAVED: f64 = 10.0;
const GONE: f64 = 4.0;
/// Two of a name this near each other are one, in metres.
const SAME: f32 = 4.0;
/// What isn't there is missed from this near, in metres.
const BESIDE: f32 = 8.0;

/// What has been come across, by landblock.
#[derive(Debug, Default)]
pub struct Met {
    world: String,
    path: Option<PathBuf>,
    places: BTreeMap<u16, Vec<Place>>,
    unsaved: bool,
    looked: f64,
    saved: f64,
    /// Since when each thing beside the player has been missing, by its room and name.
    missing: HashMap<(u16, String), f64>,
}

impl Met {
    /// What was come across in landblock `block`.
    #[must_use]
    pub fn of(&self, block: u16) -> &[Place] {
        self.places.get(&block).map_or(&[], Vec::as_slice)
    }

    /// Reads what was kept for the world `state` is on, once, from the settings folder `dir`.
    pub fn load(&mut self, state: &GameState, dir: Option<&Path>) {
        let world = state.server_id.as_deref().unwrap_or(&state.address);
        if world.is_empty() || self.world == world {
            return;
        }
        self.save();
        world.clone_into(&mut self.world);
        self.path = dir.map(|d| d.join(file_name(world)));
        self.places.clear();
        self.missing.clear();
        let text = self
            .path
            .as_ref()
            .and_then(|p| pyreal_client_runtime::platform::files::read_to_string(p).ok())
            .unwrap_or_default();
        for block in text.lines().filter_map(|l| l.strip_prefix('#')) {
            if let Ok(block) = u16::from_str_radix(block, 16) {
                self.places.insert(block, dungeon_marks::read(&text, block));
            }
        }
    }

    /// Notes what stands about the player on `floors`. Whether anything changed.
    pub fn look(&mut self, state: &GameState, floors: &Floors, time: f64) -> bool {
        if self.unsaved && time - self.saved > SAVED {
            self.save();
            self.saved = time;
        }
        let (Some((x, y, z)), Some((room, _))) = (state.local, state.standing()) else {
            return false;
        };
        if (time - self.looked).abs() < EVERY {
            return false;
        }
        self.looked = time;
        let mut here: Vec<Place> = Vec::new();
        for t in &state.targets {
            let bits = state.blip_bits.get(&t.id).copied().unwrap_or(0);
            let kind = match aw::mark_of(t.kind, bits, false) {
                Mark::Portal => Kind::Exit,
                Mark::Person | Mark::Vendor if !state.pets_near.contains_key(&t.id) => Kind::Person,
                Mark::Thing if t.name.ends_with("Chest") => Kind::Chest,
                _ => continue,
            };
            let at = spot_of((x, y), state.heading, t.dx, t.dy);
            let height = z + state.heights.get(&t.id).copied().unwrap_or(0.0);
            let level = floors.level_at(at, height);
            if let Some((cell, _)) = floors.floor_cell(level, at) {
                here.push(Place {
                    block: floors.block,
                    kind,
                    cell,
                    at,
                    z: height,
                    turn: 0.0,
                    name: t.name.clone(),
                    note: String::new(),
                    to: None,
                });
            }
        }
        let one = |a: &Place, b: &Place| {
            a.kind == b.kind && a.name == b.name && hypotf(a.at.0 - b.at.0, a.at.1 - b.at.1) <= SAME
        };
        let kept = self.places.entry(floors.block).or_default();
        let before = kept.len();
        let missing = &mut self.missing;
        kept.retain(|m| {
            let beside = m.cell == room && hypotf(m.at.0 - x, m.at.1 - y) <= BESIDE;
            let key = (m.cell, m.name.clone());
            if !beside || here.iter().any(|t| one(t, m)) {
                missing.remove(&key);
                return true;
            }
            time - *missing.entry(key).or_insert(time) < GONE
        });
        let mut changed = kept.len() != before;
        for t in here {
            if !kept.iter().any(|m| one(m, &t)) {
                kept.push(t);
                changed = true;
            }
        }
        self.unsaved |= changed;
        changed
    }

    /// Writes what has changed.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.unsaved) {
            return;
        }
        if let Some(path) = &self.path {
            let text: String = self
                .places
                .iter()
                .filter(|(_, m)| !m.is_empty())
                .map(|(b, m)| dungeon_marks::to_text(*b, m))
                .collect();
            if let Err(e) = std::fs::write(path, text) {
                tracing::warn!("what was come across in dungeons was not kept: {e}");
            }
        }
    }
}

/// The file the world `world`'s dungeons are kept in.
fn file_name(world: &str) -> String {
    let safe: String = world
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("horizon-dungeon-marks-{safe}.txt")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::game::{Blip, BlipKind};

    fn seen(name: &str, dx: f32) -> GameState {
        GameState {
            address: "test:1".into(),
            in_dungeon: true,
            cell: Some(0x0001_0100),
            local: Some((5.0, 5.0, 0.0)),
            targets: vec![Blip {
                id: pyreal_primitives::ObjectId(7),
                dx,
                dy: 0.0,
                kind: BlipKind::Portal,
                colour: 0,
                shape: 0,
                name: name.into(),
            }],
            ..GameState::default()
        }
    }

    #[test]
    fn a_portal_come_across_is_kept_for_its_world_until_it_is_gone() {
        let dir = std::env::temp_dir().join(format!("pyreal-met-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let floors = Floors::of_rooms(1, &[(0x100, (0.0, 0.0, 20.0, 10.0), 0.0)]);
        let state = seen("Drift Network", 3.0);
        let mut met = Met::default();
        met.load(&state, Some(&dir));
        assert!(met.look(&state, &floors, 1.0));
        assert!(!met.look(&state, &floors, 2.0), "it is the same portal");
        met.save();

        let mut again = Met::default();
        again.load(&state, Some(&dir));
        let kept = again.of(1);
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].kind, kept[0].name.as_str(), kept[0].at),
            (Kind::Exit, "Drift Network", (8.0, 5.0))
        );
        // Out of range it stays; back beside it with nothing there, it goes.
        let mut away = GameState {
            targets: Vec::new(),
            local: Some((19.0, 5.0, 0.0)),
            ..seen("", 0.0)
        };
        assert!(!again.look(&away, &floors, 3.0));
        away.local = Some((5.0, 5.0, 0.0));
        assert!(!again.look(&away, &floors, 4.0));
        assert!(again.look(&away, &floors, 9.0));
        assert!(again.of(1).is_empty());
        std::fs::remove_dir_all(dir).expect("the folder goes");
    }
}
