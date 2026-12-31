//! Natural Edges' stone: which surfaces of rooms and buildings' shells are drawn with their outside
//! corners round, and where a room's corners are, looked for as its block is planned
//! ([`crate::world::Planner`]). Objects keep their edges.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use glam::{Affine3A, Vec3};
use pyreal_art_pack::ArtPack;
use pyreal_assets::fingerprint::Fingerprint;
use pyreal_assets::world::LandblockInfo;
use pyreal_assets::{Decode, GfxObj, Surface};
use pyreal_dat::{DbType, RetailDatStore};
use pyreal_primitives::DataId;
use pyreal_world_data::env_cells::DecodedCell;

use crate::asset::corners::{self, Edge};
use crate::asset::material::MaterialOverrides;
use crate::asset::mesh::{cell_mesh, gfxobj_mesh, MeshData};
use crate::asset::object::{frame_affine, object_parts};
use crate::pack::PackOverrides;

/// A landblock's side, metres.
const BLOCK: f32 = 192.0;
/// How many portals off a room's walls are looked at for the rest of its corners.
const PORTALS_OFF: usize = 2;

/// The narrowest face of a building's shell whose corner rounds, metres.
const NARROW: f32 = 0.4;

/// How near two buildings stand to hide each other's walls, metres.
const TOUCHING: f32 = 0.05;

/// A room's or a building part's mesh as made, and which of its surfaces are stone.
#[derive(Debug)]
pub struct Room {
    pub mesh: MeshData,
    pub stone: Vec<bool>,
}

/// A room with corners to round, and those corners.
#[derive(Debug, Clone)]
pub struct RoomCorners {
    pub room: Arc<Room>,
    pub edges: Vec<Edge>,
}

/// The corners of a building's shell to round, by its parts' graphics objects.
pub type Shell = Vec<(u32, Arc<Vec<Edge>>)>;

/// A building's part, and the parts that touch it and where in its frame, in whole millimetres.
type ShellKey = (u32, Vec<(u32, [i32; 12])>);

/// A building's part where it stands, and its box.
struct Standing {
    building: Option<usize>,
    gfxobj: u32,
    solid: Arc<Room>,
    at: Affine3A,
    low: Vec3,
    high: Vec3,
}

/// A room's environment, cell structure and surfaces.
type RoomKey = (u32, u16, Vec<u32>);

/// What finding stone's corners takes: the pack that names the stone, and memos shared by the
/// threads that plan and the one that places.
pub struct Rounding {
    pack: PackOverrides,
    // ORDER-OK: memos, looked up by id and never iterated.
    prints: Mutex<HashMap<u32, Option<Fingerprint>>>,
    rooms: Mutex<HashMap<RoomKey, Arc<Room>>>,
    solids: Mutex<HashMap<u32, Option<Arc<Room>>>>,
    shells: Mutex<HashMap<ShellKey, Arc<Vec<Edge>>>>,
}

impl std::fmt::Debug for Rounding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rounding").finish_non_exhaustive()
    }
}

impl Rounding {
    #[must_use]
    pub fn new(pack: Arc<ArtPack>) -> Self {
        Self {
            pack: PackOverrides(pack),
            prints: Mutex::default(),
            rooms: Mutex::default(),
            solids: Mutex::default(),
            shells: Mutex::default(),
        }
    }

    fn print_of(&self, store: &RetailDatStore, id: DataId) -> Option<Fingerprint> {
        let known = |m: &Mutex<HashMap<u32, Option<Fingerprint>>>| {
            m.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&id.0)
                .copied()
        };
        if let Some(p) = known(&self.prints) {
            return p;
        }
        let print = pyreal_art_pack::fingerprint::of_record(store, id);
        self.prints
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.0, print);
        print
    }

    /// Whether each of `mesh`'s surfaces is a wall the pack rounds (`rounds`), with a height.
    pub fn stone_of(&self, store: &RetailDatStore, mesh: &MeshData) -> Vec<bool> {
        mesh.submeshes
            .iter()
            .map(|s| {
                let Some(surface) = s.surface else {
                    return false;
                };
                let picture = store
                    .read_typed(DbType::Surface, surface)
                    .ok()
                    .and_then(|b| {
                        Surface::decode_payload_in(store.era_of(surface), surface, &b).ok()
                    })
                    .and_then(|s| s.orig_texture_id);
                let maps = self
                    .pack
                    .maps_for(surface, picture, &[], false, &|t| self.print_of(store, t));
                maps.rounds && maps.height.is_some()
            })
            .collect()
    }

    /// Room `d`'s mesh as made and its stone, kept by its shape.
    fn room(&self, store: &RetailDatStore, d: &DecodedCell) -> Arc<Room> {
        let key = (
            d.cell.environment.0,
            d.cell.cell_struct,
            d.cell.surfaces.iter().map(|s| s.0).collect::<Vec<_>>(),
        );
        let rooms = || self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = rooms().get(&key) {
            return Arc::clone(r);
        }
        let mesh = cell_mesh(d.structure(), &d.cell.surfaces);
        let stone = self.stone_of(store, &mesh);
        let made = Arc::new(Room { mesh, stone });
        rooms().insert(key, Arc::clone(&made));
        made
    }

    /// The outside corners of each of a block's `rooms`' stone, in their order: none for a room
    /// without any. The rooms up to [`PORTALS_OFF`] portals off carry a room's walls on.
    #[must_use]
    pub fn block(&self, store: &RetailDatStore, rooms: &[DecodedCell]) -> Vec<Option<RoomCorners>> {
        let shapes: Vec<Arc<Room>> = rooms.iter().map(|d| self.room(store, d)).collect();
        // ORDER-OK: looked up by id.
        let places: HashMap<u32, usize> = rooms
            .iter()
            .enumerate()
            .map(|(k, d)| (d.id.0 & 0xFFFF, k))
            .collect();
        rooms
            .iter()
            .enumerate()
            .map(|(k, d)| {
                let room = shapes.get(k)?;
                if !room.stone.contains(&true) {
                    return None;
                }
                let mut near = vec![k];
                let mut from = 0;
                for _ in 0..PORTALS_OFF {
                    let to = near.len();
                    for r in from..to {
                        let cell = &rooms.get(*near.get(r)?)?.cell;
                        for p in cell.portals.iter().filter(|p| p.flags & 4 == 0) {
                            if let Some(&o) = places.get(&(p.other_cell_id & 0xFFFF)) {
                                if !near.contains(&o) {
                                    near.push(o);
                                }
                            }
                        }
                    }
                    from = to;
                }
                let back = frame_affine(&d.cell.frame).inverse();
                let beside: Vec<corners::Beside> = near
                    .iter()
                    .skip(1)
                    .filter_map(|&o| {
                        let (shape, other) = (shapes.get(o)?, rooms.get(o)?);
                        Some(corners::Beside {
                            mesh: &shape.mesh,
                            rounds: &shape.stone,
                            at: back * frame_affine(&other.cell.frame),
                        })
                    })
                    .collect();
                let edges = rounded(&room.mesh, &room.stone, &beside);
                (!edges.is_empty()).then(|| RoomCorners {
                    room: Arc::clone(room),
                    edges,
                })
            })
            .collect()
    }

    /// Graphics object `id`'s mesh as made and its stone, kept by its id.
    fn solid(&self, store: &RetailDatStore, id: DataId) -> Option<Arc<Room>> {
        let solids = || self.solids.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(s) = solids().get(&id.0) {
            return s.clone();
        }
        let made = store
            .read_typed(DbType::GfxObj, id)
            .ok()
            .and_then(|b| GfxObj::decode_payload_in(store.era_of(id), id, &b).ok())
            .map(|g| {
                let mesh = gfxobj_mesh(&g);
                let stone = self.stone_of(store, &mesh);
                Arc::new(Room { mesh, stone })
            });
        solids().insert(id.0, made.clone());
        made
    }

    /// The parts of `info`'s buildings, whose block stands at `origin`; `own` marks them as the
    /// ones to round.
    fn standing(
        &self,
        store: &RetailDatStore,
        info: &LandblockInfo,
        origin: Vec3,
        own: bool,
    ) -> Vec<Standing> {
        let mut out = Vec::new();
        for (k, b) in info.buildings.iter().enumerate() {
            let place = Affine3A::from_translation(origin) * frame_affine(&b.frame);
            for part in object_parts(store, b.id) {
                let Some(solid) = self.solid(store, part.gfxobj) else {
                    continue;
                };
                let at = place * part.transform;
                let points = solid.mesh.vertices.iter();
                let (low, high) = points
                    .map(|v| at.transform_point3(Vec3::from(v.position)))
                    .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
                out.push(Standing {
                    building: own.then_some(k),
                    gfxobj: part.gfxobj.0,
                    solid,
                    at,
                    low,
                    high,
                });
            }
        }
        out
    }

    /// The corners of each of a block's buildings' shells, in `info`'s order. A building that
    /// touches another (a length of a fort's wall) has none where they meet; `near` gives the
    /// information of the block so many blocks east and north.
    #[must_use]
    pub fn shells(
        &self,
        store: &RetailDatStore,
        info: &LandblockInfo,
        near: &dyn Fn(i32, i32) -> Option<LandblockInfo>,
    ) -> Vec<Shell> {
        let mut parts = self.standing(store, info, Vec3::ZERO, true);
        let own = parts.len();
        for dx in -1..=1_i16 {
            for dy in -1..=1_i16 {
                let past = |d: i16, low: f32, high: f32| match d {
                    0 => true,
                    1 => high > BLOCK - TOUCHING,
                    _ => low < TOUCHING,
                };
                let reached = parts[..own]
                    .iter()
                    .any(|p| past(dx, p.low.x, p.high.x) && past(dy, p.low.y, p.high.y));
                if (dx, dy) == (0, 0) || !reached {
                    continue;
                }
                if let Some(i) = near(dx.into(), dy.into()) {
                    let origin = Vec3::new(f32::from(dx), f32::from(dy), 0.0) * BLOCK;
                    parts.extend(self.standing(store, &i, origin, false));
                }
            }
        }
        let mut out: Vec<Shell> = vec![Vec::new(); info.buildings.len()];
        for (i, p) in parts.iter().enumerate() {
            let Some(shell) = p.building.and_then(|k| out.get_mut(k)) else {
                continue;
            };
            let edges = self.part(p, i, &parts);
            // A part a building has twice keeps the corners both have.
            if let Some((_, had)) = shell.iter_mut().find(|(g, _)| *g == p.gfxobj) {
                let both = had
                    .iter()
                    .filter(|e| edges.iter().any(|o| o.key() == e.key()));
                *had = Arc::new(both.cloned().collect());
            } else {
                shell.push((p.gfxobj, edges));
            }
        }
        out
    }

    /// The corners of part `p`, `parts`' `i`th, kept by it and what touches it.
    fn part(&self, p: &Standing, i: usize, parts: &[Standing]) -> Arc<Vec<Edge>> {
        if !p.solid.stone.contains(&true) {
            return Arc::default();
        }
        let back = p.at.inverse();
        let touching: Vec<(&Standing, Affine3A)> = parts
            .iter()
            .enumerate()
            .filter(|(k, o)| {
                *k != i
                    && o.low.cmple(p.high + TOUCHING).all()
                    && o.high.cmpge(p.low - TOUCHING).all()
            })
            .map(|(_, o)| (o, back * o.at))
            .collect();
        let whole = |v: f32| pyreal_primitives::num::to_i32((v * 1000.0).round());
        let key = (
            p.gfxobj,
            touching
                .iter()
                .map(|(o, at)| (o.gfxobj, at.to_cols_array().map(whole)))
                .collect::<Vec<_>>(),
        );
        let shells = || self.shells.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(e) = shells().get(&key) {
            return Arc::clone(e);
        }
        let beside: Vec<corners::Beside> = touching
            .iter()
            .map(|(o, at)| corners::Beside {
                mesh: &o.solid.mesh,
                rounds: &o.solid.stone,
                at: *at,
            })
            .collect();
        let edges = rounded_shell(&p.solid.mesh, &p.solid.stone);
        let made = Arc::new(corners::uncovered(edges, &beside, TOUCHING));
        shells().insert(key, Arc::clone(&made));
        made
    }
}

/// The outside corners of `mesh`'s `stone` surfaces.
#[must_use]
pub fn rounded(mesh: &MeshData, stone: &[bool], beside: &[corners::Beside]) -> Vec<Edge> {
    corners::edges(mesh, &|k| stone.get(k).copied().unwrap_or(false), beside)
}

/// [`rounded`] for a building's shell, whose posts and trim keep their edges.
#[must_use]
pub fn rounded_shell(mesh: &MeshData, stone: &[bool]) -> Vec<Edge> {
    let mut edges = rounded(mesh, stone, &[]);
    edges.retain(|e| e.most >= NARROW * corners::SHARE);
    edges
}
