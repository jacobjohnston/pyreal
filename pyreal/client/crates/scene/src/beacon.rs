//! The waypoint's beacon as the world draws it: where it stands in render space and the height of
//! the land there, read from the dats on a thread of its own when a new place is asked for.

use std::sync::Arc;
use std::thread::JoinHandle;

use glam::Vec2;
use pyreal_dat::RetailDatStore;
use pyreal_engine::land::LandField;
use pyreal_engine::waypoint_beacon::{ground, height_on, Beacon, Spot, WaypointBeacon};
use pyreal_engine::world::Region;

/// The beacon asked for, how it shows now, and its land's height once read.
#[derive(Debug, Default)]
pub struct BeaconState {
    wanted: Option<Spot>,
    beacon: Beacon,
    /// Its look, kept while it fades out.
    spiral: bool,
    /// The engine's clock at the last frame.
    clock: f64,
    reading: Option<(Spot, JoinHandle<Option<f32>>)>,
    /// The place last read: its height, or none where nobody stands (a dungeon's block).
    read: Option<(Spot, Option<f32>)>,
}

impl BeaconState {
    /// The beacon for the frames until the next call.
    pub fn set(&mut self, beacon: Option<pyreal_client_contract::overlay::WaypointBeacon>) {
        #[allow(clippy::cast_possible_truncation)] // a cell's top half
        let spot = beacon.map(|b| Spot {
            block: (b.cell >> 16) as u16,
            x: b.x,
            y: b.y,
        });
        self.wanted = spot;
        self.spiral = beacon.map_or(self.spiral, |b| b.spiral);
    }

    /// Gone at once, with what was read: the world is another or none.
    pub fn forget(&mut self) {
        self.beacon.forget();
        self.reading = None;
        self.read = None;
    }

    /// The frame's beacon at the engine's `clock`, on `land` where it is loaded. `corner` takes a
    /// place metres from the world's south-west corner to render space (added).
    pub fn frame(
        &mut self,
        store: &Arc<RetailDatStore>,
        region: &Arc<Region>,
        land: Option<&LandField>,
        corner: Vec2,
        clock: f64,
    ) -> Option<WaypointBeacon> {
        #[allow(clippy::cast_possible_truncation)] // a frame's seconds
        let dt = (clock - self.clock).max(0.0) as f32;
        self.clock = clock;
        self.read_ground(store, region);
        let place = |s: Spot| {
            let (bx, by) = (f32::from(s.block >> 8), f32::from(s.block & 0xFF));
            Vec2::new(bx * 192.0 + s.x, by * 192.0 + s.y) + corner
        };
        let height = self
            .wanted
            .zip(self.read)
            .filter(|(w, (s, _))| w == s)
            .and_then(|(w, (_, z))| {
                land.and_then(|l| height_on(l, place(w)))
                    .or(z)
                    .filter(|_| z.is_some())
            });
        let (at, z, shown) = self.beacon.step(self.wanted, height, dt)?;
        Some(WaypointBeacon {
            at: place(at).extend(z),
            shown,
            spiral: self.spiral,
        })
    }

    /// Reads the wanted place's height on a thread, once.
    fn read_ground(&mut self, store: &Arc<RetailDatStore>, region: &Arc<Region>) {
        if self.reading.as_ref().is_some_and(|(_, h)| h.is_finished()) {
            self.read = self
                .reading
                .take()
                .map(|(s, h)| (s, h.join().unwrap_or(None)));
        }
        let Some(w) = self.wanted else { return };
        if self.reading.is_some() || self.read.is_some_and(|(s, _)| s == w) {
            return;
        }
        let (store, region) = (Arc::clone(store), Arc::clone(region));
        let spawned = std::thread::Builder::new()
            .name("waypoint beacon".into())
            .spawn(move || ground(&store, &region, w.block, w.x, w.y));
        match spawned {
            Ok(h) => self.reading = Some((w, h)),
            Err(e) => {
                tracing::warn!("the waypoint beacon's thread did not start: {e}");
                self.read = Some((w, None));
            }
        }
    }
}
