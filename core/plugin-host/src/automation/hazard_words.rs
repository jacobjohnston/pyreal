//! RynthAi's `/ra hazard` words, ported from `HandleHazardCommand` in `RynthAiCommands` and what
//! it calls. They mark the cell the character stands in as a hazard and unmark it, list a
//! dungeon's hazard cells and the objects near, list the pictures on the cell's surfaces, learn
//! the lava or acid floor the character stands on, and keep the list of floor pictures. The cells
//! go into the patrol's live set and `DungeonHazards\XXXX.txt`, and the pictures into
//! `HazardTextures.txt`, both through [`super::files::hazards`]. Each change raises the hazard
//! version, so a running patrol is laid again. The cells and pictures are read from the game's
//! data the plugin host is given. A word sent by a meta comes with neither the frame nor the data,
//! and the words that need them say to type them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use pyreal_assets::{Decode, EnvCell, Environment, LandblockInfo, Surface};
use pyreal_client_runtime::frame_hook::HookFrame;
use pyreal_navigation::dungeon::hazards::RARE_FRACTION_MAX;
use pyreal_navigation::NavSource;
use pyreal_physics::{DrawnPolygon, DungeonCell, EnvCellGeometry, SetupGeometry};
use pyreal_primitives::{CellId, DataId};

use super::files::hazards::{read_hazard_textures, write_hazard_textures};
use super::Native;
use crate::gamedata::PluginGameData;

/// The most objects `near` lists (`ScanNearbyLandscape`'s 20).
pub const NEAR_MOST: usize = 20;

/// What `/ra hazard` with no word, or one it doesn't know, says.
pub const HELP: [&str; 8] = [
    "/ra hazard add, del, list, near, surfaces, learnhere or texture.",
    "  add marks the cell you stand in as a hazard, and the patrol turns round at it.",
    "  del unmarks the cell you stand in.",
    "  list says the hazard cells recorded in this dungeon.",
    "  near lists the objects nearby and the cells they stand in.",
    "  surfaces lists the picture on each of your cell's surfaces, and which are on its floor.",
    "  learnhere, stood on lava or acid, flags the picture of its floor when the common floors lack it.",
    "  texture add, del or list 0x<id> keeps the list of lava and acid floor pictures.",
];

/// What a word that needs the game as the player sees it says when a meta sends it.
const TYPE_IT: &str = "Type this one yourself. It reads what is near you.";

/// What the surface words say without the game's data files.
const NO_DATA: &str =
    "The game's data files aren't open here, so the cell's surfaces can't be read.";

/// What a change to the picture list says with no settings folder to keep it in.
const NO_FOLDER: &str = "Hazard textures could not be saved. The settings folder is missing.";

/// Whether `/ra hazard` with `args` only reads, so anyone may ask it.
#[must_use]
pub fn only_reads(args: &[String]) -> bool {
    let w = |i: usize| {
        args.get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    match w(0).as_str() {
        "add" | "mark" | "del" | "rm" | "remove" | "unmark" | "learnhere" | "learn" => false,
        "texture" | "tex" => !matches!(w(1).as_str(), "add" | "del" | "rm" | "remove"),
        _ => true,
    }
}

/// A hex id as the player types one, `0x` before it or not (`TryParseHexUint`).
#[must_use]
pub fn parse_hex(s: &str) -> Option<u32> {
    let t = s.trim();
    let hex = match (t.get(..2), t.get(2..)) {
        (Some(x), Some(rest)) if x.eq_ignore_ascii_case("0x") => rest,
        _ => t,
    };
    if hex.is_empty() || hex.starts_with(['+', '-']) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// One object in the world for `near`: its id, its name, the cell it stands in, and how far it
/// is from the character across the ground in metres, `None` in another landblock.
#[derive(Debug, Clone, PartialEq)]
pub struct NearThing {
    pub id: u32,
    pub name: String,
    pub cell: u32,
    pub far: Option<f32>,
}

/// The lines of `near` (`ScanNearbyLandscape`). The objects go nearest first, those in another
/// landblock after, and no more than [`NEAR_MOST`].
#[must_use]
pub fn scan_nearby_landscape(mut things: Vec<NearThing>) -> Vec<String> {
    things.sort_by(|a, b| {
        let key = |t: &NearThing| t.far.unwrap_or(f32::MAX);
        key(a).total_cmp(&key(b)).then(a.id.cmp(&b.id))
    });
    let mut lines = vec!["Objects nearby, with the cell each stands in:".to_owned()];
    for (shown, t) in things.iter().enumerate() {
        if shown >= NEAR_MOST {
            lines.push(format!(
                "  and more. Only the nearest {NEAR_MOST} are shown."
            ));
            break;
        }
        let name = if t.name.is_empty() {
            "(no name)"
        } else {
            t.name.as_str()
        };
        lines.push(format!(
            "  {name} in cell 0x{:08X} (0x{:08X})",
            t.cell, t.id
        ));
    }
    if things.is_empty() {
        lines.push("  None seen.".to_owned());
    }
    lines
}

/// The objects placed in the world this frame, the character left out, for `near`.
fn near_things(frame: &HookFrame<'_>) -> Vec<NearThing> {
    let me = frame.view.player();
    let here = frame.places.player();
    frame
        .world
        .tables
        .weenies
        .iter()
        .filter(|(id, _)| Some(*id) != me)
        .filter_map(|(id, w)| {
            let at = frame.places.object(id)?;
            let far = here.filter(|h| h.cell.0 >> 16 == at.cell.0 >> 16).map(|h| {
                let (dx, dy) = (
                    at.frame.origin.x - h.frame.origin.x,
                    at.frame.origin.y - h.frame.origin.y,
                );
                pyreal_primitives::num::math::hypotf(dx, dy)
            });
            Some(NearThing {
                id: id.0,
                name: w.pwd.name.clone(),
                cell: at.cell.0,
                far,
            })
        })
        .collect()
}

/// What the surface words read of the game's data: a dungeon's cells and the pictures of their
/// surfaces as the patrol's floors are read, and the list of surfaces one cell has.
pub trait HazardData: NavSource {
    /// The surfaces (`0x08……`) cell `cell` lists, in its own order, empty when it can't be read
    /// (`GetCellSurfaces`'s read of the cell).
    fn cell_surfaces(&self, cell: u32) -> Vec<u32>;
}

/// The game's data as the plugin host is given it, read as the hazard words need it. Only the
/// layout of the end of retail's files is read, as the map plugins' cells are.
#[derive(Debug, Clone, Copy)]
pub struct DataCells<'a>(pub &'a dyn PluginGameData);

impl DataCells<'_> {
    fn env_cell(&self, id: u32) -> Option<EnvCell> {
        let bytes = self.0.read_cell(id)?;
        EnvCell::decode_payload(DataId(id), &bytes).ok()
    }
}

/// One dungeon cell as the patrol's floors are read from it: its turn in the landblock and its
/// drawn polygons, each with whether it is an opening and the surface its front shows. A
/// polygon's corners are taken by place in the cell's vertex list, as the planner takes them.
fn dungeon_cell(id: u32, c: &EnvCell, cs: &pyreal_assets::geometry::CellStruct) -> DungeonCell {
    let drawn = cs
        .polygons
        .iter()
        .map(|p| DrawnPolygon {
            vertices: p
                .vertex_ids
                .iter()
                .filter_map(|&i| cs.vertex_array.vertices.get(usize::from(i)))
                .map(|v| v.position)
                .collect(),
            portal: cs
                .portals
                .iter()
                .any(|&k| i32::from(k) == i32::from(p.poly_id)),
            surface: c.surfaces.get(usize::from(p.pos_surface)).map(|s| s.0),
        })
        .collect();
    DungeonCell {
        id: CellId(id),
        frame: c.frame,
        drawn,
        ..DungeonCell::default()
    }
}

impl NavSource for DataCells<'_> {
    fn env_cell(&self, _cell: CellId) -> Option<Arc<EnvCellGeometry>> {
        None
    }

    fn setup(&self, _id: DataId) -> Option<Arc<SetupGeometry>> {
        None
    }

    fn dungeon_cells(&self, block: u16) -> Vec<DungeonCell> {
        let base = u32::from(block) << 16;
        let lbi = base | 0xFFFE;
        let Some(info) = self
            .0
            .read_cell(lbi)
            .and_then(|b| LandblockInfo::decode_payload(DataId(lbi), &b).ok())
        else {
            return Vec::new();
        };
        let mut envs: BTreeMap<u32, Option<Environment>> = BTreeMap::new();
        (0..info.num_cells)
            .filter_map(|n| {
                let id = base | (0x0100 + n);
                let c = self.env_cell(id)?;
                let env = envs.entry(c.environment.0).or_insert_with(|| {
                    self.0
                        .read_portal(c.environment.0)
                        .and_then(|b| Environment::decode_payload(c.environment, &b).ok())
                });
                let cs = env.as_ref()?.cells.get(usize::from(c.cell_struct))?;
                Some(dungeon_cell(id, &c, cs))
            })
            .collect()
    }

    fn surface_texture(&self, surface: u32) -> Option<u32> {
        let bytes = self.0.read_portal(surface)?;
        Surface::decode_payload(DataId(surface), &bytes)
            .ok()?
            .orig_texture_id
            .map(|t| t.0)
    }
}

impl HazardData for DataCells<'_> {
    fn cell_surfaces(&self, cell: u32) -> Vec<u32> {
        self.env_cell(cell)
            .map(|c| c.surfaces.iter().map(|s| s.0).collect())
            .unwrap_or_default()
    }
}

impl Native {
    /// `/ra hazard` and what follows it (`HandleHazardCommand`). `frame` is the game as the player
    /// typing it sees it and `data` the game's data files, both `None` for a meta's word.
    ///
    /// # Errors
    /// Why it was not done, as RynthAi's failing replies say it.
    pub fn hazard_word(
        &mut self,
        args: &[String],
        frame: Option<&HookFrame<'_>>,
        data: Option<&dyn PluginGameData>,
    ) -> Result<String, String> {
        let near = frame.map(near_things);
        let cells = data.map(DataCells);
        self.hazard_answer(args, near, cells.as_ref().map(|c| c as &dyn HazardData))
    }

    /// [`Self::hazard_word`] over what was read of the frame and the data.
    ///
    /// # Errors
    /// Why it was not done.
    pub fn hazard_answer(
        &mut self,
        args: &[String],
        near: Option<Vec<NearThing>>,
        data: Option<&dyn HazardData>,
    ) -> Result<String, String> {
        let sub = args
            .first()
            .map_or_else(|| "help".to_owned(), |s| s.to_lowercase());
        match sub.as_str() {
            "add" | "mark" => self.mark_current_cell_hazard(),
            "del" | "rm" | "remove" | "unmark" => self.unmark_current_cell_hazard(),
            "list" => self.list_dungeon_hazard_cells(),
            "near" | "scan" => near
                .map(|n| scan_nearby_landscape(n).join("\n"))
                .ok_or_else(|| TYPE_IT.to_owned()),
            "surf" | "surfaces" => self.dump_current_cell_surfaces(data),
            "learnhere" | "learn" => self.learn_hazard_texture_here(data),
            "texture" | "tex" => self.hazard_texture_word(args),
            _ => Ok(HELP.join("\n")),
        }
    }

    /// The dungeon cell the character stands in (`TryGetCurrentDungeonCell`).
    fn current_dungeon_cell(&self) -> Result<u32, String> {
        let here = self
            .world
            .obs
            .position
            .ok_or("Your character's position can't be read yet.")?;
        if here.cell & 0xFFFF < 0x0100 {
            return Err(
                "You must be inside a dungeon (cell >= 0x0100) to mark hazards.".to_owned(),
            );
        }
        Ok(here.cell)
    }

    /// `add` (`MarkCurrentCellHazard`).
    fn mark_current_cell_hazard(&mut self) -> Result<String, String> {
        let cell = self.current_dungeon_cell()?;
        let store = self.hazard_store();
        Ok(
            if self
                .dun_patrol
                .hazards
                .add_hazard_cell(cell, store.as_ref())
            {
                format!(
                "Marked cell 0x{cell:08X} as a hazard. The patrol will avoid it, and it is saved. A running patrol is laid again round it."
            )
            } else {
                format!("Cell 0x{cell:08X} was already marked as a hazard.")
            },
        )
    }

    /// `del` (`UnmarkCurrentCellHazard`).
    fn unmark_current_cell_hazard(&mut self) -> Result<String, String> {
        let cell = self.current_dungeon_cell()?;
        let store = self.hazard_store();
        Ok(
            if self
                .dun_patrol
                .hazards
                .remove_hazard_cell(cell, store.as_ref())
            {
                format!("Unmarked hazard cell 0x{cell:08X}.")
            } else {
                format!("Cell 0x{cell:08X} was not marked as a hazard.")
            },
        )
    }

    /// `list` (`ListDungeonHazardCells`). The cells kept for the dungeon are merged in first, as a
    /// patrol laid there merges them, so the list has them before any patrol is.
    fn list_dungeon_hazard_cells(&mut self) -> Result<String, String> {
        let here = self
            .world
            .obs
            .position
            .ok_or("Your character's position can't be read yet.")?;
        let lb = u16::try_from(here.cell >> 16).unwrap_or(0);
        let store = self.hazard_store();
        self.dun_patrol
            .hazards
            .seed_hazards_from_store(lb, store.as_ref());
        let cells = self.dun_patrol.hazards.get_hazard_cells_for_landblock(lb);
        if cells.is_empty() {
            return Ok(format!("No hazard cells recorded for dungeon 0x{lb:04X}."));
        }
        let mut lines = vec![format!(
            "Hazard cells in dungeon 0x{lb:04X} ({}):",
            cells.len()
        )];
        lines.extend(cells.iter().map(|&c| {
            let you = if c == here.cell {
                " (you are here)"
            } else {
                ""
            };
            format!("  0x{c:08X}{you}")
        }));
        Ok(lines.join("\n"))
    }

    /// The list of floor pictures read again from `HazardTextures.txt`, the floors read for it
    /// kept, and the file's path, `None` with no settings folder.
    fn reload_hazard_textures(&mut self) -> Option<PathBuf> {
        let path = self.files.as_ref().map(|f| f.hazard_textures_path());
        let list = path
            .as_deref()
            .map(read_hazard_textures)
            .unwrap_or_default();
        self.dun_patrol.surfaces.reload(list);
        path
    }

    /// The list of floor pictures written back (`DungeonHazardSurfaces.Persist`), and the hazard
    /// version raised so a running patrol is laid again with it.
    fn keep_hazard_textures(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.dun_patrol.hazards.hazard_textures_changed();
        write_hazard_textures(path, self.dun_patrol.surfaces.textures())
    }

    /// `surfaces` (`DumpCurrentCellSurfaces`): each surface of the cell and its picture, marked
    /// where it is on the cell's walkable floor and where it is on the list. Only a picture on the
    /// floor marks a cell.
    fn dump_current_cell_surfaces(
        &mut self,
        data: Option<&dyn HazardData>,
    ) -> Result<String, String> {
        let cell = self.current_dungeon_cell()?;
        let data = data.ok_or(NO_DATA)?;
        self.reload_hazard_textures();
        let surfaces = data.cell_surfaces(cell);
        if surfaces.is_empty() {
            return Ok(format!("Cell 0x{cell:08X} has no readable surfaces."));
        }
        let hz = &mut self.dun_patrol.surfaces;
        let floor = hz.get_cell_floor_textures(cell, data);
        let mut lines = vec![format!(
            "Cell 0x{cell:08X} has {} surface(s). Only a picture on its floor marks it a hazard.",
            surfaces.len()
        )];
        for s in surfaces {
            let tex = hz.resolve_orig_texture_id(data, s);
            let idx = s & 0xFFFF;
            if tex == 0 {
                lines.push(format!("  surface 0x{idx:04X}, one color"));
                continue;
            }
            let on_floor = floor.contains(&tex);
            let place = if on_floor { ", on the floor" } else { "" };
            let tag = match (hz.is_hazard_texture(tex), on_floor) {
                (true, true) => ", a hazard",
                (true, false) => ", flagged but not on this floor",
                (false, _) => "",
            };
            lines.push(format!(
                "  surface 0x{idx:04X}, picture 0x{tex:08X}{place}{tag}"
            ));
        }
        lines.push(
            "On a lava or acid floor, use /ra hazard learnhere, or /ra hazard texture add 0x<id> with a picture on the floor."
                .to_owned(),
        );
        Ok(lines.join("\n"))
    }

    /// `learnhere` (`LearnHazardTextureHere`): the pictures on this cell's floor that are rare
    /// across the dungeon's floors go on the list.
    fn learn_hazard_texture_here(
        &mut self,
        data: Option<&dyn HazardData>,
    ) -> Result<String, String> {
        let cell = self.current_dungeon_cell()?;
        let data = data.ok_or(NO_DATA)?;
        let path = self.reload_hazard_textures().ok_or(NO_FOLDER)?;
        let learned = self
            .dun_patrol
            .surfaces
            .learn_from_cell(cell, data, RARE_FRACTION_MAX);
        if learned.is_empty() {
            return Err("No rare floor texture found here to flag. If this is lava, use /ra hazard surfaces and then /ra hazard texture add 0x<id>.".to_owned());
        }
        self.keep_hazard_textures(&path)?;
        let mut lines: Vec<String> = learned
            .iter()
            .map(|t| format!("Flagged hazard texture 0x{t:08X}."))
            .collect();
        lines.push("A running patrol is laid again round every cell with that floor.".to_owned());
        Ok(lines.join("\n"))
    }

    /// `texture add|del|list 0x<id>` (`HandleHazardTextureCommand`). A word other than add and
    /// del lists.
    fn hazard_texture_word(&mut self, args: &[String]) -> Result<String, String> {
        let sub = args
            .get(1)
            .map_or_else(|| "list".to_owned(), |s| s.to_lowercase());
        let id = args.get(2).and_then(|s| parse_hex(s));
        let path = self.reload_hazard_textures();
        match sub.as_str() {
            "add" => {
                let tex = id.ok_or("/ra hazard texture add takes a texture's id, as 0x<id>.")?;
                let path = path.ok_or(NO_FOLDER)?;
                if !self.dun_patrol.surfaces.add_hazard_texture(tex) {
                    return Ok(format!("Texture 0x{tex:08X} was already flagged."));
                }
                self.keep_hazard_textures(&path)?;
                Ok(format!(
                    "Added hazard texture 0x{tex:08X}. A running patrol is laid again round it."
                ))
            }
            "del" | "rm" | "remove" => {
                let tex = id.ok_or("/ra hazard texture del takes a texture's id, as 0x<id>.")?;
                let path = path.ok_or(NO_FOLDER)?;
                if !self.dun_patrol.surfaces.remove_hazard_texture(tex) {
                    return Ok(format!("Texture 0x{tex:08X} was not flagged."));
                }
                // The floor cells the picture marked are in the live set. They go with every
                // other live cell, and the cells kept on disk come back at the next patrol, so
                // the patrol laid again walks that floor.
                self.dun_patrol.hazards.clear_all_live_hazards();
                self.keep_hazard_textures(&path)?;
                Ok(format!("Removed hazard texture 0x{tex:08X}."))
            }
            _ => {
                let list = self.dun_patrol.surfaces.list_hazard_textures();
                if list.is_empty() {
                    return Ok("No hazard textures flagged. Stand on lava and use /ra hazard learnhere, or /ra hazard surfaces and then texture add.".to_owned());
                }
                let mut lines = vec![format!("Hazard textures ({}):", list.len())];
                lines.extend(list.iter().map(|t| format!("  0x{t:08X}")));
                Ok(lines.join("\n"))
            }
        }
    }
}

#[cfg(test)]
#[path = "hazard_words_tests.rs"]
mod tests;
