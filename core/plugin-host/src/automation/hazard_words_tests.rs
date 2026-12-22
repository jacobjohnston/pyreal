//! The `/ra hazard` words over a settings folder of their own and a small dungeon written as the
//! game's data files hold it: four cells, one floored with lava, each with a wall.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use pyreal_assets::geometry::CellStruct;
use pyreal_assets::{BspNode, BspTree, EnvCell, Environment, LandblockInfo, Polygon, Surface};
use pyreal_assets::{SwVertex, VertexArray};
use pyreal_automation::Place;
use pyreal_primitives::{DataId, Frame, Vec3};

use super::*;
use crate::automation::files::hazards::DungeonHazardStore;

const BLOCK: u16 = 0x0199;
const LAVA_CELL: u32 = 0x0199_0100;
const STONE_CELL: u32 = 0x0199_0101;
const LAVA: u32 = 0x0500_AAAA;
const STONE: u32 = 0x0500_BBBB;
const WALL: u32 = 0x0500_CCCC;

/// A folder of its own, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "pyreal-hazard-words-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("a folder");
        Self(p)
    }

    /// A character logged in, standing in `cell`.
    fn login(&self, cell: u32) -> Native {
        let mut n = Native::open(Some(&self.0), "Thistledown", "Mira");
        stand(&mut n, cell);
        n
    }

    fn textures(&self) -> PathBuf {
        self.0.join("RynthSuite").join("HazardTextures.txt")
    }

    fn store(&self) -> DungeonHazardStore {
        DungeonHazardStore::new(&self.0.join("RynthSuite").join("DungeonHazards"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stand(n: &mut Native, cell: u32) {
    n.world.obs.position = Some(Place {
        cell,
        x: 5.0,
        y: 5.0,
        z: 0.0,
    });
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

/// The game's data files, as records by id.
#[derive(Debug, Default)]
struct Data {
    cell: BTreeMap<u32, Vec<u8>>,
    portal: BTreeMap<u32, Vec<u8>>,
}

impl PluginGameData for Data {
    fn read_cell(&self, id: u32) -> Option<Vec<u8>> {
        self.cell.get(&id).cloned()
    }
    fn read_portal(&self, id: u32) -> Option<Vec<u8>> {
        self.portal.get(&id).cloned()
    }
}

fn leaf() -> BspTree {
    BspTree {
        nodes: vec![BspNode {
            tag: 0x4C45_4146,
            leaf_index: Some(0),
            ..BspNode::default()
        }],
    }
}

fn polygon(poly_id: i16, surface: u16, vertex_ids: &[u16]) -> Polygon {
    Polygon {
        poly_id,
        num_pts: u8::try_from(vertex_ids.len()).expect("few"),
        stippling: 4,
        sides_type: 0,
        pos_surface: surface,
        neg_surface: 0,
        vertex_ids: vertex_ids.to_vec(),
        pos_uv_indices: None,
        neg_uv_indices: None,
    }
}

fn surface(texture: Option<u32>) -> Vec<u8> {
    Surface {
        surface_type: if texture.is_some() { 2 } else { 1 },
        orig_texture_id: texture.map(DataId),
        orig_palette_id: texture.map(|_| DataId(0)),
        color_value: if texture.is_some() {
            None
        } else {
            Some(0xFF80_4020)
        },
        translucency: 0.0,
        luminosity: 0.0,
        diffuse: 1.0,
    }
    .encode()
}

/// Four cells of one shape: a ten metre floor and a wall. The first is floored with lava, the
/// others with stone, and the first lists a surface of one colour too.
fn dungeon() -> Data {
    let at = |id: i16, x: f32, y: f32, z: f32| SwVertex {
        id,
        position: Vec3::new(x, y, z),
        normal: Vec3::new(0.0, 0.0, 1.0),
        uvs: Vec::new(),
    };
    let shape = CellStruct {
        cellstruct_id: 0,
        vertex_array: VertexArray {
            vertex_type: 1,
            vertices: vec![
                at(0, 0.0, 0.0, 0.0),
                at(1, 10.0, 0.0, 0.0),
                at(2, 10.0, 10.0, 0.0),
                at(3, 0.0, 10.0, 0.0),
                at(4, 10.0, 0.0, 3.0),
                at(5, 0.0, 0.0, 3.0),
            ],
        },
        polygons: vec![polygon(0, 0, &[0, 1, 2, 3]), polygon(1, 1, &[0, 1, 4, 5])],
        portals: Vec::new(),
        cell_bsp: leaf(),
        physics_polygons: Vec::new(),
        physics_bsp: leaf(),
        drawing_bsp: None,
    };
    let env = DataId(0x0D00_0001);
    let mut d = Data::default();
    d.portal.insert(
        env.0,
        Environment {
            id: env,
            cells: vec![shape],
        }
        .encode(),
    );
    d.portal.insert(0x0800_0001, surface(Some(LAVA)));
    d.portal.insert(0x0800_0002, surface(Some(STONE)));
    d.portal.insert(0x0800_0003, surface(Some(WALL)));
    d.portal.insert(0x0800_0004, surface(None));
    let lbi = DataId(u32::from(BLOCK) << 16 | 0xFFFE);
    d.cell.insert(
        lbi.0,
        LandblockInfo {
            id: lbi,
            num_cells: 4,
            objects: Vec::new(),
            pack_mask: 0,
            buildings: Vec::new(),
            restrictions: None,
        }
        .encode(),
    );
    for n in 0..4u32 {
        let id = LAVA_CELL + n;
        let floor = if n == 0 { 0x0800_0001 } else { 0x0800_0002 };
        let mut surfaces = vec![DataId(floor), DataId(0x0800_0003)];
        if n == 0 {
            surfaces.push(DataId(0x0800_0004));
        }
        let c = EnvCell {
            id: DataId(id),
            flags: 0,
            cell_id_repeat: id,
            surfaces,
            environment: env,
            cell_struct: 0,
            frame: Frame::default(),
            portals: Vec::new(),
            visible_cells: Vec::new(),
            static_objects: Vec::new(),
            restriction_obj: None,
        };
        d.cell.insert(id, c.encode());
    }
    d
}

#[test]
fn the_words_that_only_read_are_told_from_those_that_change_and_ids_read_as_rynthai_reads_them() {
    for reads in [
        "", "list", "near", "scan", "surfaces", "texture", "tex list", "what",
    ] {
        assert!(only_reads(&words(reads)), "{reads}");
    }
    for changes in [
        "add",
        "MARK",
        "del",
        "unmark",
        "learnhere",
        "texture add",
        "tex rm",
    ] {
        assert!(!only_reads(&words(changes)), "{changes}");
    }
    assert_eq!(parse_hex("0x0500279C"), Some(0x0500_279C));
    assert_eq!(parse_hex(" 0500279c "), Some(0x0500_279C));
    assert_eq!(parse_hex("0X1"), Some(1));
    for bad in ["banana", "", "0x", "+5", "-5", "0x1FFFFFFFF"] {
        assert_eq!(parse_hex(bad), None, "{bad}");
    }
}

#[test]
fn with_no_word_or_an_unknown_one_the_words_are_listed() {
    let s = Scratch::new();
    let mut n = s.login(LAVA_CELL);
    let help = n.hazard_word(&[], None, None).expect("said");
    assert_eq!(help, HELP.join("\n"));
    assert_eq!(n.hazard_word(&words("what"), None, None), Ok(help));
}

#[test]
fn a_cell_marked_by_hand_is_kept_listed_and_unmarked_and_lays_a_running_patrol_again() {
    let s = Scratch::new();
    let mut n = s.login(LAVA_CELL + 2);
    let v = n.dun_patrol.hazards.hazard_version();
    assert_eq!(
        n.hazard_word(&words("add"), None, None),
        Ok("Marked cell 0x01990102 as a hazard. The patrol will avoid it, and it is saved. A running patrol is laid again round it.".to_owned())
    );
    assert_ne!(
        n.dun_patrol.hazards.hazard_version(),
        v,
        "the patrol is laid again"
    );
    assert_eq!(
        s.store().load(BLOCK),
        [LAVA_CELL + 2],
        "kept for later visits"
    );
    assert_eq!(
        n.hazard_word(&words("mark"), None, None),
        Ok("Cell 0x01990102 was already marked as a hazard.".to_owned())
    );
    // Another dungeon's cell kept earlier is not listed here, and one kept here is.
    s.store().append(BLOCK, LAVA_CELL + 3);
    s.store().append(0x586B, 0x586B_0101);
    stand(&mut n, LAVA_CELL);
    assert_eq!(
        n.hazard_word(&words("list"), None, None),
        Ok("Hazard cells in dungeon 0x0199 (2):\n  0x01990102\n  0x01990103".to_owned())
    );
    stand(&mut n, LAVA_CELL + 3);
    let list = n.hazard_word(&words("list"), None, None).expect("listed");
    assert!(list.ends_with("  0x01990103 (you are here)"), "{list}");
    let v = n.dun_patrol.hazards.hazard_version();
    assert_eq!(
        n.hazard_word(&words("del"), None, None),
        Ok("Unmarked hazard cell 0x01990103.".to_owned())
    );
    assert_ne!(n.dun_patrol.hazards.hazard_version(), v);
    assert_eq!(s.store().load(BLOCK), [LAVA_CELL + 2]);
    assert_eq!(
        n.hazard_word(&words("remove"), None, None),
        Ok("Cell 0x01990103 was not marked as a hazard.".to_owned())
    );
    stand(&mut n, 0x5E00_0000);
    assert_eq!(
        n.hazard_word(&words("list"), None, None),
        Ok("No hazard cells recorded for dungeon 0x5E00.".to_owned())
    );
}

#[test]
fn outdoors_or_with_no_place_a_cell_is_not_marked() {
    let s = Scratch::new();
    let mut n = s.login(0xA9B4_0021);
    for w in ["add", "del", "surfaces", "learnhere"] {
        assert_eq!(
            n.hazard_word(&words(w), None, None),
            Err("You must be inside a dungeon (cell >= 0x0100) to mark hazards.".to_owned()),
            "{w}"
        );
    }
    n.world.obs.position = None;
    assert_eq!(
        n.hazard_word(&words("add"), None, None),
        Err("Your character's position can't be read yet.".to_owned())
    );
    assert!(s.store().list_landblocks().is_empty());
}

#[test]
fn the_texture_list_is_kept_in_rynthais_file_and_each_change_lays_a_running_patrol_again() {
    let s = Scratch::new();
    let mut n = s.login(LAVA_CELL);
    assert_eq!(
        n.hazard_word(&words("texture"), None, None),
        Ok("No hazard textures flagged. Stand on lava and use /ra hazard learnhere, or /ra hazard surfaces and then texture add.".to_owned())
    );
    let v = n.dun_patrol.hazards.hazard_version();
    assert_eq!(
        n.hazard_word(&words("texture add 0x0500279C"), None, None),
        Ok("Added hazard texture 0x0500279C. A running patrol is laid again round it.".to_owned())
    );
    assert_ne!(n.dun_patrol.hazards.hazard_version(), v);
    assert_eq!(read_hazard_textures(&s.textures()), [0x0500_279C]);
    let text = std::fs::read_to_string(s.textures()).expect("written");
    assert!(text.starts_with("# Lava and acid floor textures"), "{text}");
    assert_eq!(
        n.hazard_word(&words("tex add 500279c"), None, None),
        Ok("Texture 0x0500279C was already flagged.".to_owned())
    );
    // The player edits the file by hand meanwhile.
    std::fs::write(s.textures(), "0x0500279C\r\n0x05000001\r\n").expect("written");
    assert_eq!(
        n.hazard_word(&words("texture list"), None, None),
        Ok("Hazard textures (2):\n  0x05000001\n  0x0500279C".to_owned())
    );
    // Taking one off lets the floor it marked be walked: the live cells go, and the kept ones
    // come back at the next patrol.
    let store = s.store();
    n.dun_patrol.hazards.add_hazard_cell(LAVA_CELL + 1, &store);
    n.dun_patrol.hazards.seed_surface_hazards([LAVA_CELL + 2]);
    let v = n.dun_patrol.hazards.hazard_version();
    assert_eq!(
        n.hazard_word(&words("texture del 0x05000001"), None, None),
        Ok("Removed hazard texture 0x05000001.".to_owned())
    );
    assert_ne!(n.dun_patrol.hazards.hazard_version(), v);
    assert_eq!(n.dun_patrol.hazards.hazard_cell_count(), 0);
    n.dun_patrol.hazards.seed_hazards_from_store(BLOCK, &store);
    assert_eq!(
        n.dun_patrol.hazards.get_hazard_cells_for_landblock(BLOCK),
        [LAVA_CELL + 1],
        "the cell marked by hand comes back"
    );
    assert_eq!(read_hazard_textures(&s.textures()), [0x0500_279C]);
    assert_eq!(
        n.hazard_word(&words("texture rm 0x05000001"), None, None),
        Ok("Texture 0x05000001 was not flagged.".to_owned())
    );
    assert_eq!(
        n.hazard_word(&words("texture add banana"), None, None),
        Err("/ra hazard texture add takes a texture's id, as 0x<id>.".to_owned())
    );
    assert_eq!(
        n.hazard_word(&words("texture del"), None, None),
        Err("/ra hazard texture del takes a texture's id, as 0x<id>.".to_owned())
    );
    // With no settings folder there is nowhere to keep the list.
    let mut nowhere = Native::open(None, "Thistledown", "Mira");
    assert_eq!(
        nowhere.hazard_word(&words("texture add 0x05000001"), None, None),
        Err("Hazard textures could not be saved. The settings folder is missing.".to_owned())
    );
}

#[test]
fn learning_here_flags_the_lava_floor_and_never_the_common_one() {
    let s = Scratch::new();
    let data = dungeon();
    let mut n = s.login(STONE_CELL);
    assert_eq!(
        n.hazard_word(&words("learnhere"), None, None),
        Err(
            "The game's data files aren't open here, so the cell's surfaces can't be read."
                .to_owned()
        )
    );
    assert_eq!(
        n.hazard_word(&words("learn"), None, Some(&data)),
        Err("No rare floor texture found here to flag. If this is lava, use /ra hazard surfaces and then /ra hazard texture add 0x<id>.".to_owned()),
        "stone floors three cells of four"
    );
    assert!(read_hazard_textures(&s.textures()).is_empty());
    stand(&mut n, LAVA_CELL);
    let v = n.dun_patrol.hazards.hazard_version();
    assert_eq!(
        n.hazard_word(&words("learnhere"), None, Some(&data)),
        Ok("Flagged hazard texture 0x0500AAAA.\nA running patrol is laid again round every cell with that floor.".to_owned())
    );
    assert_ne!(n.dun_patrol.hazards.hazard_version(), v);
    assert_eq!(
        read_hazard_textures(&s.textures()),
        [LAVA],
        "the wall is never taken"
    );
    assert!(
        n.hazard_word(&words("learnhere"), None, Some(&data))
            .is_err(),
        "already on the list"
    );
}

#[test]
fn the_cells_surfaces_say_their_pictures_and_which_floor_is_a_hazard() {
    let s = Scratch::new();
    let data = dungeon();
    let mut n = s.login(LAVA_CELL);
    assert_eq!(
        n.hazard_word(&words("surfaces"), None, None),
        Err(
            "The game's data files aren't open here, so the cell's surfaces can't be read."
                .to_owned()
        )
    );
    let before = n
        .hazard_word(&words("surf"), None, Some(&data))
        .expect("said");
    assert_eq!(
        before,
        "Cell 0x01990100 has 3 surface(s). Only a picture on its floor marks it a hazard.\n\
         \x20 surface 0x0001, picture 0x0500AAAA, on the floor\n\
         \x20 surface 0x0003, picture 0x0500CCCC\n\
         \x20 surface 0x0004, one color\n\
         On a lava or acid floor, use /ra hazard learnhere, or /ra hazard texture add 0x<id> with a picture on the floor."
    );
    std::fs::create_dir_all(s.textures().parent().expect("a folder")).expect("made");
    std::fs::write(s.textures(), "0x0500AAAA\r\n0x0500CCCC\r\n").expect("written");
    let after = n
        .hazard_word(&words("surfaces"), None, Some(&data))
        .expect("said");
    assert!(
        after.contains("  surface 0x0001, picture 0x0500AAAA, on the floor, a hazard\n"),
        "{after}"
    );
    assert!(
        after.contains("  surface 0x0003, picture 0x0500CCCC, flagged but not on this floor\n"),
        "{after}"
    );
    stand(&mut n, LAVA_CELL + 9);
    assert_eq!(
        n.hazard_word(&words("surfaces"), None, Some(&data)),
        Ok("Cell 0x01990109 has no readable surfaces.".to_owned())
    );
}

#[test]
fn near_lists_the_nearest_objects_first_and_twenty_at_most() {
    let s = Scratch::new();
    let mut n = s.login(LAVA_CELL);
    assert_eq!(
        n.hazard_word(&words("near"), None, None),
        Err("Type this one yourself. It reads what is near you.".to_owned())
    );
    let thing = |id: u32, name: &str, far: Option<f32>| NearThing {
        id,
        name: name.to_owned(),
        cell: LAVA_CELL + id % 3,
        far,
    };
    let said = n
        .hazard_answer(
            &words("scan"),
            Some(vec![
                thing(7, "Pool of Lava", Some(9.0)),
                thing(5, "", Some(2.0)),
                thing(3, "Far Torch", None),
            ]),
            None,
        )
        .expect("said");
    assert_eq!(
        said,
        "Objects nearby, with the cell each stands in:\n\
         \x20 (no name) in cell 0x01990102 (0x00000005)\n\
         \x20 Pool of Lava in cell 0x01990101 (0x00000007)\n\
         \x20 Far Torch in cell 0x01990100 (0x00000003)"
    );
    let many: Vec<NearThing> = (0..25u16)
        .map(|i| thing(u32::from(i), "Torch", Some(f32::from(i))))
        .collect();
    let lines = scan_nearby_landscape(many);
    assert_eq!(lines.len(), 1 + NEAR_MOST + 1);
    assert_eq!(
        lines[NEAR_MOST + 1],
        "  and more. Only the nearest 20 are shown."
    );
    assert_eq!(
        scan_nearby_landscape(Vec::new()),
        [
            "Objects nearby, with the cell each stands in:",
            "  None seen."
        ]
    );
}

#[test]
fn a_meta_may_mark_and_list_and_is_told_to_type_the_words_that_read_the_game() {
    let s = Scratch::new();
    let mut n = s.login(LAVA_CELL);
    let word = crate::botwords::read("ra", &words("hazard add")).expect("reads");
    assert!(n.answer_word("ra", word, true).is_ok());
    assert_eq!(s.store().load(BLOCK), [LAVA_CELL]);
    let word = crate::botwords::read("ra", &words("hazard surfaces")).expect("reads");
    assert_eq!(
        n.answer_word("ra", word, true),
        Err(
            "The game's data files aren't open here, so the cell's surfaces can't be read."
                .to_owned()
        )
    );
}
