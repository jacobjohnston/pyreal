//! Places from the retail data, for the simulator's real places: a dungeon's cells or a window of
//! outdoor land loaded the way the client loads them, the client's own planner over them, a
//! dungeon's rooms as a patrol finds them, and the floors and walls the scripted body walks on
//! ([`crate::plugins::Geometry`]). A dungeon's doors, levers, pressure plates and hot spots come
//! from `places.tsv`, taken from the launch world database ([`fixtures`]).
//!
//! It opens the dats under `$PYREAL_TEST_DAT_DIR`, `$PYREAL_TEST_PRETOD_DAT_DIR` and
//! `$PYREAL_TEST_LAUNCH_DAT_DIR`, so its scenarios run in the `dat` tier.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pyreal_dat::RetailDatStore;
use pyreal_navigation::LandNavSource;
use pyreal_navigation::{NavConfig, NavWorld, RoomGraph, StaticPlacement};
use pyreal_physics::SetupGeometry;
use pyreal_primitives::{CellId, DataId, Frame, LandblockId, Position, Quat, Vec3};
use pyreal_world_data::env_cells::static_geometry;
use pyreal_world_data::land_source::DatLandSource;
use pyreal_world_data::setup::SetupPartStats;

/// The retail data sets the client supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    EndOfRetail,
    Feb2005,
    Launch1999,
}

impl Era {
    pub const ALL: [Self; 3] = [Self::EndOfRetail, Self::Feb2005, Self::Launch1999];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::EndOfRetail => "End of Retail",
            Self::Feb2005 => "2005",
            Self::Launch1999 => "1999",
        }
    }

    /// The weakness tables' era for it.
    #[must_use]
    pub const fn weakness(self) -> &'static str {
        match self {
            Self::EndOfRetail => "eor",
            Self::Feb2005 => "infiltration",
            Self::Launch1999 => "launch",
        }
    }

    /// Its store, opened once per process.
    ///
    /// # Panics
    /// When its data folder isn't set or doesn't open.
    #[must_use]
    pub fn store(self) -> Arc<RetailDatStore> {
        type Once = std::sync::OnceLock<Arc<RetailDatStore>>;
        static EOR: Once = Once::new();
        static FEB: Once = Once::new();
        static LAUNCH: Once = Once::new();
        let (cell, open): (&Once, fn() -> RetailDatStore) = match self {
            Self::EndOfRetail => (&EOR, pyreal_dat::testing::open_store_or_fail),
            Self::Feb2005 => (&FEB, pyreal_dat::testing::open_classic_store_or_fail),
            Self::Launch1999 => (&LAUNCH, pyreal_dat::testing::open_launch_store_or_fail),
        };
        Arc::clone(cell.get_or_init(|| Arc::new(open())))
    }
}

/// A named dungeon of an era: its landblock, and where its portal puts the character (cell and
/// place in it), when the patrol starts there rather than on the largest floor.
#[derive(Debug, Clone, Copy)]
pub struct Named {
    pub name: &'static str,
    pub era: Era,
    pub block: u16,
    pub entry: Option<(u32, [f32; 3])>,
}

/// The dungeons the scenarios run in, per era.
pub const DUNGEONS: &[Named] = &[
    Named {
        name: "Glenden Wood Dungeon",
        era: Era::EndOfRetail,
        block: 0x01E3,
        entry: None,
    },
    Named {
        name: "Glenden Wood Dungeon",
        era: Era::Feb2005,
        block: 0x01E3,
        entry: None,
    },
    Named {
        name: "Glenden Wood Dungeon",
        era: Era::Launch1999,
        block: 0x01E3,
        entry: None,
    },
    Named {
        name: "Mount Lethe Magma Tubes",
        era: Era::Launch1999,
        block: 0x0146,
        entry: Some((0x0146_029B, [70.0, -20.0, 0.0])),
    },
    Named {
        name: "Virindi Fort",
        era: Era::Feb2005,
        block: 0x0140,
        entry: Some((0x0140_0206, [50.0, -10.0, 0.0])),
    },
    Named {
        name: "Grievous Vault",
        era: Era::Launch1999,
        block: 0x0189,
        entry: Some((0x0189_0321, [139.79, -66.58, 6.0])),
    },
    Named {
        name: "Crater Caves Dungeon",
        era: Era::EndOfRetail,
        block: 0x019A,
        entry: Some((0x019A_02CA, [40.0, -150.0, 0.0])),
    },
];

/// The landblock north of Holtburg's middle, for the hunts outdoors.
pub const HOLTBURG: Named = Named {
    name: "Holtburg",
    era: Era::EndOfRetail,
    block: 0xA9B4,
    entry: None,
};

type SetupFn = Box<dyn Fn(DataId) -> Option<Arc<SetupGeometry>>>;
type LandFn = Box<dyn Fn(LandblockId) -> Vec<StaticPlacement>>;
type Nav = NavWorld<LandNavSource<Arc<DatLandSource>, SetupFn, LandFn>>;

/// Floors from the retail data: the planner over them, and the route it planned last.
pub struct Floors {
    store: Arc<RetailDatStore>,
    nav: RefCell<Nav>,
    /// The last route planned: where to, its corners, and how many more times it serves.
    route: RefCell<Option<(Position, Vec<Position>, u32)>>,
}

/// A dungeon loaded from the retail data: its floors, its rooms, and where a patrol starts.
pub struct Dungeon {
    pub name: &'static str,
    pub era: Era,
    pub block: u16,
    pub floors: Floors,
    pub rooms: RoomGraph,
    /// A place on the largest walkable floor.
    pub start: Position,
}

impl std::fmt::Debug for Floors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Floors").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Dungeon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dungeon")
            .field("name", &self.name)
            .field("era", &self.era)
            .field("rooms", &self.rooms.len())
            .finish_non_exhaustive()
    }
}

impl Floors {
    /// The planner over `blocks` of `era`: their cells and, `outdoors`, their land, buildings and
    /// what stands on the land.
    fn load(era: Era, blocks: &[u16], outdoors: bool) -> Self {
        let store = era.store();
        let region = pyreal_world_data::landblock::load_region(&store).expect("the region decodes");
        let land =
            Arc::new(DatLandSource::new(Arc::clone(&store), &region).expect("the height table"));
        let mut placed: HashMap<u16, Vec<StaticPlacement>> = HashMap::new();
        for &b in blocks {
            land.load_block_cells(LandblockId(b));
            if outdoors {
                let statics =
                    pyreal_client_runtime::world_build::land_placements(&store, &region, b);
                placed.insert(
                    b,
                    statics
                        .iter()
                        .map(|s| StaticPlacement {
                            id: s.id,
                            frame: s.frame,
                            scale: s.scale,
                        })
                        .collect(),
                );
            }
        }
        let memo: Mutex<HashMap<u32, Option<Arc<SetupGeometry>>>> = Mutex::new(HashMap::new());
        let setup_store = Arc::clone(&store);
        let setups: SetupFn = Box::new(move |id: DataId| {
            let mut m = memo
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            m.entry(id.0)
                .or_insert_with(|| {
                    static_geometry(&setup_store, id, &mut SetupPartStats::default()).map(Arc::new)
                })
                .clone()
        });
        // Only the loaded blocks answer, as only they are resident in the client.
        let land_statics: LandFn =
            Box::new(move |b: LandblockId| placed.get(&b.0).cloned().unwrap_or_default());
        let config = NavConfig {
            margin_blocks: 0,
            ..NavConfig::default()
        };
        let nav = NavWorld::new(
            LandNavSource {
                land,
                setups,
                land_statics,
            },
            config,
        );
        Self {
            store,
            nav: RefCell::new(nav),
            route: RefCell::new(None),
        }
    }

    /// How far across a setup reaches: its widest cylinder or sphere (a hot spot's patch).
    #[must_use]
    pub fn reach_of(&self, setup: u32) -> Option<f32> {
        let g = static_geometry(&self.store, DataId(setup), &mut SetupPartStats::default())?;
        g.cyl_spheres
            .iter()
            .map(|c| c.radius)
            .chain(g.spheres.iter().map(|s| s.radius))
            .reduce(f32::max)
            .or((g.radius > 0.0).then_some(g.radius))
    }

    /// The floor under or over `p`, however far up or down, within `reach` across.
    #[must_use]
    pub fn ground(&self, p: &Position, reach: f32) -> Option<Position> {
        let mut nav = self.nav.borrow_mut();
        let region = nav.region(p.cell).ok()?;
        let i = region.nearest_place(p, reach)?;
        Some(region.position(i))
    }
}

impl Dungeon {
    /// `d`'s cells, planner and rooms.
    ///
    /// # Panics
    /// When the data doesn't open or the dungeon has no rooms.
    #[must_use]
    pub fn load(d: &Named) -> Self {
        let floors = Floors::load(d.era, &[d.block], false);
        let (start, rooms) = {
            let mut nav = floors.nav.borrow_mut();
            let first = CellId(d.entry.map_or((u32::from(d.block) << 16) | 0x0100, |e| e.0));
            let region = nav.region(first).expect("the dungeon's first cell loads");
            let start = if let Some((cell, [x, y, z])) = d.entry {
                let at =
                    Position::new(CellId(cell), Frame::new(Vec3::new(x, y, z), Quat::IDENTITY));
                let i = region
                    .nearest_place(&at, 3.0)
                    .expect("a floor at the portal's end");
                region.position(i)
            } else {
                let (label, sizes) = region.components();
                let biggest = sizes
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, s)| **s)
                    .map_or(0, |(i, _)| u32::try_from(i).unwrap_or(0));
                let seed = region
                    .places()
                    .find(|i| label.get(i) == Some(&biggest))
                    .expect("a walkable floor");
                region.position(seed)
            };
            // Through its doorways and on down the drops off its ledges, as the client builds them.
            let mut build = nav.room_build(&start).expect("the dungeon has rooms");
            let region = nav.region(first).expect("the dungeon's first cell loads");
            let rooms = loop {
                let mut budget = 1_000_000;
                if let Some(g) = build.advance(region, &mut budget) {
                    break g;
                }
            };
            (start, rooms)
        };
        Self {
            name: d.name,
            era: d.era,
            block: d.block,
            floors,
            rooms,
            start,
        }
    }
}

/// A landblock of outdoor land from the retail data, planned in alone (no margin round it), so
/// one region serves everything in it.
pub struct Land {
    pub name: &'static str,
    pub era: Era,
    pub block: u16,
    pub floors: Floors,
}

impl std::fmt::Debug for Land {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Land")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Land {
    /// `d`'s landblock.
    ///
    /// # Panics
    /// When the data doesn't open.
    #[must_use]
    pub fn load(d: &Named) -> Self {
        Self {
            name: d.name,
            era: d.era,
            block: d.block,
            floors: Floors::load(d.era, &[d.block], true),
        }
    }

    /// The middle of the landblock, on its ground.
    #[must_use]
    pub fn middle(&self) -> Option<Position> {
        let cell = CellId((u32::from(self.block) << 16) | 1);
        let mut p = Position::new(cell, Frame::new(Vec3::new(96.0, 96.0, 0.0), Quat::IDENTITY));
        if !pyreal_physics::landdefs::adjust_to_outside(&mut p.cell, &mut p.frame.origin) {
            return None;
        }
        self.floors.ground(&p, 8.0)
    }
}

impl Floors {
    /// The clear place within `reach` across of `p` and a step up or down, as a position.
    fn place_within(&self, p: &Position, reach: f32) -> Option<Position> {
        let mut nav = self.nav.borrow_mut();
        let region = nav.region(p.cell).ok()?;
        let at = region
            .nearest_place(p, reach)
            .map(|i| region.position(i))
            .filter(|at| (at.frame.origin.z - p.frame.origin.z).abs() <= STEP)?;
        // Where the body is, on that place's floor and in its cell: the floor's grid is only
        // where to look, not where to stand. Across a landblock's edge, the place itself.
        if at.cell.0 >> 16 != p.cell.0 >> 16 {
            return Some(at);
        }
        let mut out = *p;
        if !pyreal_plugin_host::places::outdoors(at.cell)
            || !pyreal_plugin_host::places::outdoors(p.cell)
        {
            out.cell = at.cell;
        }
        out.frame.origin.z = at.frame.origin.z;
        Some(out)
    }
}

/// How far up or down a body steps from one frame to the next, metres.
const STEP: f32 = 1.2;
/// How far across from a clear place the body may stand, metres: about the planner's margin.
const STAND_REACH: f32 = 0.35;

impl crate::plugins::Geometry for Floors {
    fn hazard(&self, p: &Position) {
        if !self.nav.borrow_mut().learn_hazard(p).is_empty() {
            *self.route.borrow_mut() = None;
        }
    }

    fn stand(&self, p: &Position) -> Option<Position> {
        self.place_within(p, STAND_REACH)
    }

    fn open(&self, p: &Position) -> bool {
        self.place_within(p, 0.3).is_some()
    }

    fn route(&self, from: &Position, to: &Position) -> Option<Vec<Position>> {
        // A walk asks every frame: the route planned a moment ago serves for a second, its
        // corners passed dropped.
        if let Some((goal, corners, left)) = self.route.borrow_mut().as_mut() {
            if *left > 0 && pyreal_navigation::global_distance(goal, to) < 0.1 {
                *left -= 1;
                while corners.len() > 1
                    && pyreal_navigation::global_distance(from, &corners[0]) <= 0.6
                {
                    corners.remove(0);
                }
                let mut out = vec![*from];
                out.extend(corners.iter().copied());
                return Some(out);
            }
        }
        let out = self.plan(from, to)?;
        *self.route.borrow_mut() = Some((*to, out[1..].to_vec(), 30));
        Some(out)
    }
}

impl Floors {
    fn plan(&self, from: &Position, to: &Position) -> Option<Vec<Position>> {
        let path = self.nav.borrow_mut().plan(from, to).ok()?;
        // From where the body stands, past the corners it is already at: the grid's nearest
        // corner can lie just behind it.
        let last = path.waypoints.len().saturating_sub(1);
        let mut out = vec![*from];
        out.extend(
            path.waypoints
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(i, w)| {
                    *i == last || pyreal_navigation::global_distance(from, &w.position) > 0.6
                })
                .map(|(_, w)| w.position),
        );
        Some(out)
    }
}

impl crate::plugins::Geometry for Dungeon {
    fn hazard(&self, p: &Position) {
        crate::plugins::Geometry::hazard(&self.floors, p);
    }

    fn stand(&self, p: &Position) -> Option<Position> {
        crate::plugins::Geometry::stand(&self.floors, p)
    }

    fn open(&self, p: &Position) -> bool {
        crate::plugins::Geometry::open(&self.floors, p)
    }

    fn route(&self, from: &Position, to: &Position) -> Option<Vec<Position>> {
        crate::plugins::Geometry::route(&self.floors, from, to)
    }
}

impl crate::plugins::Geometry for Land {
    fn hazard(&self, p: &Position) {
        crate::plugins::Geometry::hazard(&self.floors, p);
    }

    fn stand(&self, p: &Position) -> Option<Position> {
        crate::plugins::Geometry::stand(&self.floors, p)
    }

    fn open(&self, p: &Position) -> bool {
        crate::plugins::Geometry::open(&self.floors, p)
    }

    fn route(&self, from: &Position, to: &Position) -> Option<Vec<Position>> {
        crate::plugins::Geometry::route(&self.floors, from, to)
    }
}

/// What a dungeon's world database places in it that the simulator plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureKind {
    Door,
    Lever,
    Plate,
    HotSpot,
}

/// A door, lever, pressure plate or hot spot of a dungeon, as the launch world places it and turns
/// it.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub kind: FixtureKind,
    pub guid: u32,
    pub at: Position,
    pub name: String,
    /// A door no hand opens: locked, or opened only from its lever.
    pub shut: bool,
    /// The door a lever or plate opens.
    pub opens: Option<u32>,
    /// A hot spot's hurt.
    pub hot: Option<Hot>,
}

/// A hot spot's hurt: `damage`, less up to `variance` of it, every `every` seconds, and what the
/// server says (`%i` the amount).
#[derive(Debug, Clone)]
pub struct Hot {
    pub damage: u32,
    pub variance: f64,
    pub every: f64,
    /// Its damage type (0x200 mana, 0x100 stamina; the rest health).
    pub damage_type: u32,
    pub talk: String,
    pub setup: u32,
}

/// The doors, levers, plates and hot spots of a few dungeons.
const PLACES: &str = include_str!("places.tsv");

/// The fixtures of `block` in `places.tsv` (traps left out).
///
/// # Panics
/// When a row doesn't read.
#[must_use]
pub fn fixtures(block: u16) -> Vec<Fixture> {
    let want = format!("{block:04X}");
    PLACES
        .lines()
        .filter(|l| !l.starts_with('#') && l.starts_with(&want))
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let kind = match c[1] {
                "door" => FixtureKind::Door,
                "lever" if c[8] == "Lever" => FixtureKind::Lever,
                "plate" => FixtureKind::Plate,
                "hotspot" => FixtureKind::HotSpot,
                _ => return None,
            };
            let num = |i: usize| c[i].parse::<f32>().expect("a number");
            let cell = u32::from_str_radix(c[4], 16).expect("a cell");
            let hot = (kind == FixtureKind::HotSpot).then(|| Hot {
                damage: c[11].parse().expect("damage"),
                variance: c[12].parse().expect("variance"),
                every: c[13].parse().expect("a cycle"),
                damage_type: c[14].parse().expect("a damage type"),
                talk: c[15].to_owned(),
                setup: u32::from_str_radix(c[16], 16).expect("a setup"),
            });
            Some(Fixture {
                kind,
                guid: c[2].parse().expect("a guid"),
                at: Position::new(
                    CellId(cell),
                    Frame::new(
                        Vec3::new(num(5), num(6), num(7)),
                        Quat::new(num(17), num(18), num(19), num(20)),
                    ),
                ),
                name: c[8].to_owned(),
                shut: c[9] == "1",
                opens: c[10].split(',').next().and_then(|g| g.parse().ok()),
                hot,
            })
        })
        .collect()
}
