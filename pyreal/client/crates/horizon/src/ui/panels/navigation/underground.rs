//! Which of a route's steps stand in a dungeon. A step keeps only its map coordinates and height,
//! and a dungeon's are its landblock's place on the world grid, most often out at sea, so the
//! rooms of the landblocks round it are read to tell it.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use pyreal_dat::RetailDatStore;

use super::ground::metres;

/// Metres along one side of a landblock.
const BLOCK: f32 = 192.0;
/// How far outside a room's walls a step is still in it, and how far under its floor, metres.
const MARGIN: f32 = 1.0;
/// The landblocks whose dungeons may reach a step, from its own: a dungeon's rooms reach up to
/// three landblocks east of its corner and five south, and a little west and north.
const WEST: std::ops::RangeInclusive<i32> = -3..=1;
const SOUTH: std::ops::RangeInclusive<i32> = -1..=5;

/// A dungeon room's box in its landblock's metres: west, south, low, east, north and high.
type Room = [f32; 6];
/// Landblocks read off the frame, with their rooms.
type Batch = Vec<(u16, Vec<Room>)>;

/// The dungeon rooms of the landblocks a route's steps stand in, read off the frame.
#[derive(Debug, Default)]
pub struct Underground {
    /// Each landblock read, with its rooms that can't see outside; none for land alone.
    read: HashMap<u16, Arc<Vec<Room>>>,
    job: Option<JoinHandle<Batch>>,
}

/// The landblock map coordinates `at` stand in, and the metres in it.
#[must_use]
pub fn block_of(at: (f32, f32)) -> (u16, (f32, f32)) {
    let (east, north) = metres(at);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 0 to 254.
    let side = |m: f32| (m / BLOCK).floor().clamp(0.0, 254.0) as u16;
    let (x, y) = (side(east), side(north));
    (
        x << 8 | y,
        (east - f32::from(x) * BLOCK, north - f32::from(y) * BLOCK),
    )
}

/// The landblocks whose dungeons may reach map coordinates `at`, and its metres in each.
fn reaching(at: (f32, f32)) -> impl Iterator<Item = (u16, (f32, f32))> {
    let (own, (x, y)) = block_of(at);
    let (bx, by) = (i32::from(own >> 8), i32::from(own & 0xFF));
    WEST.flat_map(move |dx| SOUTH.map(move |dy| (dx, dy)))
        .filter_map(move |(dx, dy)| {
            let (nx, ny) = (u16::try_from(bx + dx).ok()?, u16::try_from(by + dy).ok()?);
            #[allow(clippy::cast_precision_loss)] // LINT-OK: a few landblocks.
            let local = (x - dx as f32 * BLOCK, y - dy as f32 * BLOCK);
            (nx < 255 && ny < 255).then_some((nx << 8 | ny, local))
        })
}

/// The rooms of landblock `block` of `store` that can't see outside, as boxes.
#[must_use]
pub fn rooms(store: &RetailDatStore, block: u16) -> Vec<Room> {
    use pyreal_primitives::frame::localtoglobal;
    use pyreal_world_data::env_cells::EnvCellLoader;
    EnvCellLoader::new()
        .load_block(store, block)
        .iter()
        .filter(|d| d.cell.flags & 1 == 0)
        .filter_map(|d| {
            // The room as drawn: its walking shape may be its floor alone.
            d.structure()
                .vertex_array
                .vertices
                .iter()
                .map(|v| localtoglobal(&d.cell.frame, v.position))
                .fold(None, |b: Option<Room>, w| {
                    Some(b.map_or([w.x, w.y, w.z, w.x, w.y, w.z], |b| {
                        [
                            b[0].min(w.x),
                            b[1].min(w.y),
                            b[2].min(w.z),
                            b[3].max(w.x),
                            b[4].max(w.y),
                            b[5].max(w.z),
                        ]
                    }))
                })
        })
        .collect()
}

/// Whether a step at `(x, y, z)` landblock metres stands in one of `rooms`: inside its walls,
/// from under its floor to below its ceiling (or on a low room's floor), so a step on the ground
/// over a cellar is not.
#[must_use]
pub fn in_rooms(rooms: &[Room], (x, y, z): (f32, f32, f32)) -> bool {
    rooms.iter().any(|r| {
        x >= r[0] - MARGIN
            && x <= r[3] + MARGIN
            && y >= r[1] - MARGIN
            && y <= r[4] + MARGIN
            && z >= r[2] - MARGIN
            && z <= (r[5] - MARGIN).max(r[2] + MARGIN)
    })
}

impl Underground {
    /// Read, off the frame, the rooms of the landblocks of `steps` (map coordinates) not read
    /// yet, from `store`.
    pub fn follow(&mut self, store: Option<Arc<RetailDatStore>>, steps: &[(f32, f32)]) {
        if let Some(job) = self.job.take_if(|j| j.is_finished()) {
            for (block, rooms) in job.join().unwrap_or_default() {
                self.read.insert(block, Arc::new(rooms));
            }
        }
        if self.job.is_some() {
            return;
        }
        let mut wanted: Vec<u16> = steps
            .iter()
            .flat_map(|at| reaching(*at).map(|(b, _)| b))
            .filter(|b| !self.read.contains_key(b))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let Some(store) = store.filter(|_| !wanted.is_empty()) else {
            return;
        };
        self.job = Some(std::thread::spawn(move || {
            wanted.into_iter().map(|b| (b, rooms(&store, b))).collect()
        }));
    }

    /// Whether a step at map coordinates `at` and height `z` stands in a dungeon; not until the
    /// landblocks round it are read.
    #[must_use]
    pub fn holds(&self, at: (f32, f32), z: f32) -> bool {
        reaching(at).any(|(block, (x, y))| {
            self.read
                .get(&block)
                .is_some_and(|rooms| in_rooms(rooms, (x, y, z)))
        })
    }

    /// Whether the landblocks round map coordinates `at` are all read.
    #[must_use]
    pub fn read(&self, at: (f32, f32)) -> bool {
        reaching(at).all(|(block, _)| self.read.contains_key(&block))
    }

    /// Take `block`'s rooms as read, for tests.
    pub fn set(&mut self, block: u16, rooms: Vec<Room>) {
        self.read.insert(block, Arc::new(rooms));
    }
}
