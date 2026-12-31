use std::sync::Arc;

use pyreal_primitives::num::math::{cosf, sinf};

use super::rows::Rows as _;
use super::*;

/// A world of sea over these terrains, each height-table step four metres.
fn world(names: &[&str]) -> MapGrid {
    let mut heights = [0.0; 256];
    for (i, h) in heights.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a table index.
        let step = i as f32;
        *h = step * 4.0;
    }
    MapGrid::new(names.iter().map(|n| (*n).to_owned()).collect(), heights)
}

/// Land over the vertices `x`, `y`, its terrain and height-table index by vertex.
fn land(
    grid: &mut MapGrid,
    x: std::ops::Range<usize>,
    y: std::ops::Range<usize>,
    at: impl Fn(usize, usize) -> (u8, u8),
) {
    for vx in x {
        for vy in y.clone() {
            let (kind, height) = at(vx, vy);
            grid.set((vx, vy), kind, height, false);
        }
    }
}

/// Vertex `(x, y)`'s own pixel, red, green and blue.
fn pixel(map: &WorldMap, (x, y): (usize, usize)) -> [u8; 3] {
    let p = map.window((CELL_PX * x + 1, CELL_PX * (LAST - y) + 1), (1, 1));
    [p.bgra[2], p.bgra[1], p.bgra[0]]
}

/// The mean color of the thirteen vertices' width about vertex `(x, y)`: the ground has a grain,
/// which evens out over it.
fn mean(map: &WorldMap, (x, y): (usize, usize)) -> [f64; 3] {
    let side = 13 * CELL_PX;
    let at = (CELL_PX * (x - 6), CELL_PX * (LAST - y - 6));
    let p = map.window(at, (side, side));
    let mut sum = [0.0; 3];
    for px in p.bgra.as_chunks::<4>().0 {
        for c in 0..3 {
            sum[c] += f64::from(px[2 - c]);
        }
    }
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred pixels.
    sum.map(|c| c / (side * side) as f64)
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= 9.0)
}

/// Whether a pixel is water: bluer than it is red.
fn watery(p: [u8; 3]) -> bool {
    p[2] > p[0].saturating_add(15)
}

const NAMES: [&str; 4] = ["WaterDeepSea", "Snow", "Unheard Of", "Grassland"];
const SNOW: u8 = 1;
const UNHEARD: u8 = 2;
const GRASS: u8 = 3;

#[test]
fn each_terrain_is_drawn_in_its_name_s_colour_whatever_its_index() {
    let mut grid = world(&NAMES);
    land(&mut grid, 400..460, 400..440, |x, _| match x {
        ..420 => (SNOW, 10),
        420..440 => (UNHEARD, 10),
        _ => (GRASS, 10),
    });
    let map = grid.prepare();
    assert!(
        near(mean(&map, (410, 420)), [204.0, 203.0, 198.0]),
        "Snow's"
    );
    assert!(
        near(mean(&map, (430, 420)), [128.0, 128.0, 128.0]),
        "no name: gray"
    );
    assert!(
        near(mean(&map, (450, 420)), [112.0, 114.0, 48.0]),
        "Grassland's"
    );
}

#[test]
fn a_slope_facing_the_north_west_light_is_lighter_and_one_facing_away_darker() {
    let mut grid = world(&NAMES);
    let rise = |from: usize, x: usize| u8::try_from(x.abs_diff(from)).unwrap_or(0);
    land(&mut grid, 400..440, 400..440, |x, _| (GRASS, rise(400, x)));
    land(&mut grid, 500..540, 400..440, |x, _| (GRASS, rise(540, x)));
    land(&mut grid, 600..640, 400..440, |x, _| {
        (if x < 620 { GRASS } else { SNOW }, 20)
    });
    let map = grid.prepare();
    let (east, west, flat) = (
        mean(&map, (420, 420)),
        mean(&map, (520, 420)),
        mean(&map, (610, 420)),
    );
    assert!(
        near(flat, [112.0, 114.0, 48.0]),
        "flat: its own color {flat:?}"
    );
    assert!(
        east.iter().zip(&flat).all(|(a, b)| a > b),
        "rising to the east it faces the light: {east:?}"
    );
    assert!(
        west.iter().zip(&flat).all(|(a, b)| a < b),
        "rising to the west it faces away: {west:?}"
    );
}

/// However steep a slope faces away from the light, its ground can still be told: no darker than
/// half its color on the flat.
#[test]
fn the_steepest_slope_away_from_the_light_is_not_black() {
    let mut grid = world(&NAMES);
    land(&mut grid, 400..408, 400..440, |x, _| {
        (GRASS, u8::try_from((407 - x) * 36).unwrap_or(0))
    });
    land(&mut grid, 500..540, 400..440, |x, _| {
        (GRASS, u8::try_from(x % 2).unwrap_or(0) + 20)
    });
    let map = grid.prepare();
    let steep = pixel(&map, (404, 420));
    assert!(steep[0] < 112 && steep[1] < 114, "in shade: {steep:?}");
    assert!(steep[0] >= 56 && steep[1] >= 57, "not black: {steep:?}");
}

/// The sea is light along the shore and darker away from it, with a ring round the coast; a lake,
/// whose shores are near on every side, has no ring.
#[test]
fn the_sea_darkens_from_the_shore_and_only_the_sea_has_rings() {
    let mut grid = world(&NAMES);
    let hilly = |x: usize, y: usize| (GRASS, u8::try_from((x + y) % 7).unwrap_or(0));
    land(&mut grid, 1000..1100, 1000..1100, hilly);
    // A lake in the middle of it, thirty landcells across.
    for x in 1035..1065 {
        for y in 1035..1065 {
            grid.set((x, y), 0, 0, false);
        }
    }
    let map = grid.prepare();
    let blue = |x: usize| pixel(&map, (x, 1053));
    let (shore, sea, deep) = (blue(1102), blue(1128), blue(1200));
    assert!(
        shore[1] > sea[1] && sea[1] > deep[1],
        "{shore:?} {sea:?} {deep:?}"
    );
    // A ring: somewhere on the way out the water grows lighter again.
    let lighter = |mut at: std::ops::Range<usize>| at.any(|x| blue(x + 1)[1] > blue(x)[1] + 2);
    assert!(lighter(1102..1112), "a ring in the sea");
    assert!(!lighter(1037..1048), "none in the lake");
}

/// Drawn on the picture the grid is a faint line every five units, through 0E and 0N, over
/// whatever is there, and on the lines whoever shows it draws ([`grid_lines`]).
#[test]
fn a_faint_grid_line_is_drawn_every_five_units_through_0e_and_0n() {
    let map = world(&NAMES).prepare();
    let sheet = draw::Sheet {
        grid: true,
        ..map.sheet(SIDE)
    };
    let at = |x: usize, y: usize| {
        let p = rows::window(&sheet, (x, y), (1, 1));
        [p.bgra[2], p.bgra[1], p.bgra[0]]
    };
    let sea = at(3135, 137);
    assert_eq!(sea, sea_colour());
    for (x, y) in [
        (3060, 137),
        (3210, 137),
        (2910, 4000),
        (100, 3063),
        (100, 2913),
    ] {
        let on = at(x, y);
        assert!(on[2] < sea[2], "({x}, {y}) {on:?}");
        assert!(on[2] > sea[2] / 2, "faint: ({x}, {y}) {on:?}");
    }
    assert_eq!(at(3063, 137), sea);
    assert_eq!(at(100, 3066), sea);
    assert!(grid_lines(false, 3059.0, 3061.0).contains(&3060.0));
    assert!(grid_lines(true, 3062.0, 3064.0).contains(&3063.0));
}

/// Whoever shows the picture draws one sea under it and past its edges, so no ocean of the
/// picture's own can differ from that beside it.
#[test]
fn the_open_sea_is_clear_and_the_land_and_its_shore_are_not() {
    let map = island();
    let mut clear = 0;
    for p in map.window((0, 0), (SIDE, SIDE)).bgra.as_chunks::<4>().0 {
        let open = [p[2], p[1], p[0]] == sea_colour();
        assert_eq!(p[3], if open { 0 } else { 255 }, "{p:?}");
        clear += usize::from(p[3] == 0);
    }
    assert!(clear > SIDE * SIDE / 2);
    let overview = map.overview();
    let alpha = |x: usize, y: usize| overview.bgra[(y * OVERVIEW_WIDE + x) * 4 + 3];
    assert_eq!((alpha(1500, 1500), alpha(0, 0)), (0, 0), "the sea");
    assert_eq!(alpha(565, 405), 255, "the island");
}

/// The shallows and the rings about a coast by the world's edge go on past it with no step at the
/// edge, and have faded into the open sea by the last of what is drawn there.
#[test]
fn the_sea_by_a_coast_goes_on_past_the_worlds_edges() {
    let mut grid = world(&NAMES);
    let hilly = |x: usize, y: usize| (GRASS, u8::try_from((x + y) % 7).unwrap_or(0));
    // Twelve landcells from the west edge, and in the north-east corner: the edge is between rings.
    land(&mut grid, 12..60, 1000..1060, hilly);
    land(&mut grid, LAST - 60..LAST - 11, LAST - 60..LAST - 11, hilly);
    let map = grid.prepare();
    let (side, past, open) = (signed(SIDE), signed(PAST), sea_colour());
    let at = |x: i64, y: i64| {
        let mut p = [0; 4];
        map.sheet(SIDE).draw_from(y, x, &mut p);
        [p[2], p[1], p[0]]
    };
    let row = signed((LAST - 1030) * CELL_PX);
    let ways: [&dyn Fn(i64) -> [u8; 3]; 3] = [
        &|out| at(-out, row),
        &|out| at(side - 1 + out, 90),
        &|out| at(side - 90, -out),
    ];
    for (n, way) in ways.into_iter().enumerate() {
        assert_ne!(way(3), open, "{n}: shallows past the edge");
        // Across the world's edge, and where the last of the sea is drawn.
        for out in (-3..3).chain(past - 12..past + 3) {
            let step = (0..3).map(|c| way(out)[c].abs_diff(way(out + 1)[c])).max();
            assert!(step <= Some(6), "{n}: a step at {out}: {step:?}");
        }
        assert_eq!(way(past), open, "{n}: open sea by the last of it");
        // A ring stands past the edge: the water grows lighter again on the way out.
        assert!(
            (3..past).any(|out| way(out + 1)[1] > way(out)[1] + 1),
            "{n}"
        );
    }
}

/// A coast that climbs one vertex in three is drawn as the slope it stands for, not as steps: its
/// edge keeps within seven tenths of a landcell across the slope, where steps would take one whole.
#[test]
fn a_coast_that_steps_across_the_vertices_is_drawn_as_a_slope() {
    let mut grid = world(&NAMES);
    land(&mut grid, 900..1000, 900..1000, |x, y| {
        (
            if y < 920 + (x - 900) / 3 { GRASS } else { 0 },
            u8::try_from((x + y) % 5).unwrap_or(0),
        )
    });
    let map = grid.prepare();
    let px = CELL_PX * FINE;
    // The edge's height up each column of pixels, in landcells.
    let (left, top) = (915 * px, (LAST - 960) * px);
    let part = map.window_at(FINE, (left, top), (60 * px, 50 * px));
    let width = part.width as usize;
    #[allow(clippy::cast_precision_loss)] // LINT-OK: a few hundred pixels.
    let edge: Vec<f64> = (0..width)
        .map(|x| {
            let down = (0..part.height as usize)
                .find(|y| {
                    let i = (y * width + x) * 4;
                    !watery([part.bgra[i + 2], part.bgra[i + 1], part.bgra[i]])
                })
                .expect("land below the sea");
            down as f64 / px as f64 + x as f64 / px as f64 / 3.0
        })
        .collect();
    let (low, high) = edge.iter().fold((f64::MAX, f64::MIN), |(low, high), e| {
        (low.min(*e), high.max(*e))
    });
    assert!(high - low < 0.7, "{low} to {high}");
}

/// A stream one vertex wide runs unbroken, across the vertices' corners as well as along them.
#[test]
fn a_stream_a_vertex_wide_is_drawn_unbroken() {
    let mut grid = world(&NAMES);
    let hilly = |x: usize, y: usize| (GRASS, u8::try_from((x + y) % 7).unwrap_or(0));
    land(&mut grid, 900..1000, 900..1000, hilly);
    for i in 0..30 {
        grid.set((920 + i, 920 + i), 0, 0, false);
        grid.set((950 + i, 949), 0, 0, false);
    }
    let map = grid.prepare();
    let px = CELL_PX * FINE;
    let wet = |x: f64, y: f64| {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        // LINT-OK: within the picture.
        let at = |v: f64| ((v + 0.5) * px as f64) as usize;
        #[allow(clippy::cast_precision_loss)] // LINT-OK: 2040.
        let p = map.window_at(FINE, (at(x), at(LAST as f64 - y)), (1, 1));
        watery([p.bgra[2], p.bgra[1], p.bgra[0]])
    };
    // But for its very ends, which are rounded.
    for step in 4..112u32 {
        let i = f64::from(step) / 4.0;
        assert!(wet(920.0 + i, 920.0 + i), "across the corners at {i}");
        assert!(wet(950.0 + i, 949.0), "along at {i}");
    }
}

#[test]
fn placeholder_land_is_left_out_and_real_land_kept() {
    let mut grid = world(&NAMES);
    let hilly = |x: usize, y: usize| (GRASS, u8::try_from((x + y) % 7).unwrap_or(0));
    // At the world's west edge.
    land(&mut grid, 0..20, 500..520, hilly);
    // Where the far north's first placeholder desert stands, 77.5E 78.5N.
    land(&mut grid, 1795..1820, 1805..1830, hilly);
    // All one terrain, dead flat.
    land(&mut grid, 800..830, 800..830, |_, _| (SNOW, 30));
    // Kept: flat but of two terrains, one terrain over hills, and a flat islet.
    land(&mut grid, 900..930, 800..830, |x, _| {
        (if x < 915 { SNOW } else { GRASS }, 30)
    });
    land(&mut grid, 1000..1030, 800..830, hilly);
    land(&mut grid, 1100..1108, 800..810, |_, _| (SNOW, 30));
    let dropped = grid.clone().drop_placeholder_land();
    let why: Vec<Why> = dropped.iter().map(|d| d.why).collect();
    assert_eq!(why, [Why::Edge, Why::Flat, Why::Desert], "{dropped:?}");
    assert_eq!(dropped[1].vertices, 900);
    assert!(
        (dropped[2].south_west.0 - 77.55).abs() < 1e-6,
        "{dropped:?}"
    );
    let map = grid.prepare();
    for gone in [(10, 510), (1807, 1817), (815, 815)] {
        assert!(watery(pixel(&map, gone)), "{gone:?}");
    }
    for kept in [(905, 815), (1015, 815), (1104, 805)] {
        assert!(!watery(pixel(&map, kept)), "{kept:?}");
    }
}

/// Road marks left on the sea's floor are not drawn; a road over water from bank to bank is.
#[test]
fn a_road_that_never_touches_land_is_not_drawn_and_a_causeway_is() {
    let map = |road: Option<usize>| {
        let mut grid = world(&NAMES);
        for x in [300..340, 360..400] {
            land(&mut grid, x, 1000..1040, |x, _| {
                (GRASS, u8::from(x % 9 == 0))
            });
        }
        if let Some(y) = road {
            grid.road[y * VERTS + 330..y * VERTS + 370].fill(true);
        }
        grid.prepare()
    };
    let drawn = |map: &WorldMap, y: usize| {
        map.window((CELL_PX * 345, CELL_PX * (LAST - y - 2)), (30, 15))
            .bgra
    };
    let bare = map(None);
    assert!(
        drawn(&map(Some(1200)), 1200) == drawn(&bare, 1200),
        "a mark on the sea's floor is drawn"
    );
    assert!(
        drawn(&map(Some(1020)), 1020) != drawn(&bare, 1020),
        "a causeway is not drawn"
    );
}

/// A map with something on it, as the tests below compare its pictures.
fn island() -> WorldMap {
    let mut grid = world(&NAMES);
    land(&mut grid, 300..700, 1500..1900, |x, y| {
        (
            if (x / 13 + y / 17) % 2 == 0 {
                SNOW
            } else {
                GRASS
            },
            u8::try_from((x * 7 + y * 3) % 61).unwrap_or(0),
        )
    });
    for x in 350..650 {
        grid.set((x, 1700), GRASS, 5, true);
    }
    grid.prepare()
}

#[test]
fn the_tiles_are_the_picture_cut_up_at_either_size_and_go_on_past_its_edges() {
    let map = island();
    for (times, col, row) in [(1, 2, 1), (FINE, 6, 4)] {
        let place = |n: usize| i32::try_from(n).expect("a tile");
        let tile = map.tile(times, (place(col), place(row)));
        assert_eq!((tile.width, tile.height), (512, 512));
        let across = map.window_at(times, (col * 512 + 256, row * 512), (512, 4));
        for r in 0..4 {
            let row = &tile.bgra[(r * 512 + 256) * 4..(r * 512 + 512) * 4];
            assert_eq!(row, &across.bgra[r * 2048..r * 2048 + 1024], "row {r}");
        }
        let last = SIDE * times / TILE;
        for corner in [(-1, -1), (place(last), place(last))] {
            let corner = map.tile(times, corner);
            assert_eq!((corner.width, corner.height), (512, 512));
        }
    }
}

/// The picture shows the same place at the same spot whatever size it is drawn at: a snowfield's
/// edges stand at the same share of the way across, to within a pixel and the coast's outline.
#[test]
fn a_place_stands_on_the_same_spot_at_every_size() {
    let mut grid = world(&NAMES);
    land(&mut grid, 800..1200, 800..1200, |x, y| {
        (SNOW, u8::try_from((x + y) % 5).unwrap_or(0))
    });
    let map = grid.prepare();
    for side in [500, 1024, OVERVIEW, SIDE] {
        let picture = rows::window(&map.sheet(side), (0, 0), (side, side));
        // Landcell 1095 up, between two grid lines.
        let row = (VERTS - 1096) * side / VERTS;
        let row = &picture.bgra[row * side * 4..][..side * 4];
        let snow: Vec<usize> = (row.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, p)| p[2] > 150)
            .map(|(x, _)| x)
            .collect();
        #[allow(clippy::cast_precision_loss)] // LINT-OK: a few thousand pixels.
        let cells = |x: usize| (x as f64 + 0.5) * VERTS as f64 / side as f64 - 0.5;
        let (first, last) = (cells(snow[0]), cells(snow[snow.len() - 1]));
        #[allow(clippy::cast_precision_loss)] // LINT-OK: as above.
        let pixel = VERTS as f64 / side as f64;
        assert!((first - 799.5).abs() < pixel + 1.0, "{side}: {first}");
        assert!((last - 1199.5).abs() < pixel + 1.0, "{side}: {last}");
    }
}

/// Built a slice of a frame at a time the overview is what it is drawn whole.
/// A square of the map about a place has that place in its middle and the map's own colours, and
/// is the open sea past the world's edges.
#[test]
fn a_square_about_a_place_is_the_map_there_and_sea_past_its_edges() {
    let map = island();
    let place = at;
    // As fine as the map's own picture, three pixels a landcell, the place in the middle pixel.
    let size = 91;
    let own = map.window((3 * 500 + 1 - 45, 3 * (LAST - 1700) + 1 - 45), (size, size));
    let about = map.about((place(1700), place(500)), 8.0 * 91.0, size);
    assert!(about == own, "not the map's own pixels");

    let [r, g, b] = sea_colour();
    for corner in [(place(0), place(0)), (place(LAST), place(LAST))] {
        let edge = map.about(corner, 3450.0, 128);
        assert_eq!((edge.width, edge.height), (128, 128));
        let all_sea = (edge.bgra.as_chunks::<4>().0.iter()).all(|p| *p == [b, g, r, 255]);
        assert!(all_sea, "{corner:?}");
    }
}

#[test]
fn the_overview_is_drawn_alike_in_bands_or_whole() {
    let map = island();
    let overview = map.overview();
    assert_eq!((overview.width, overview.height), (2178, 2178));
    let part = map.overview_part();
    for row in [300, 301, 450] {
        let mut alone = vec![0; OVERVIEW_WIDE * 4];
        part.draw_row(row, 0, &mut alone);
        let whole = &overview.bgra[row * OVERVIEW_WIDE * 4..];
        assert_eq!(alone, whole[..OVERVIEW_WIDE * 4]);
    }
}

/// The buildings a world's landblocks stand are drawn at their size and turned as they are, and
/// the pieces of a bridge that stand on its banks are bridge like those over the water.
#[test]
fn a_building_covers_its_model_s_ground_and_a_bridge_is_one_from_bank_to_bank() {
    let mut grid = world(&NAMES);
    let hilly = |x: usize, y: usize| (GRASS, u8::try_from((x + y) % 7).unwrap_or(0));
    land(&mut grid, 800..900, 800..900, hilly);
    for y in 800..900 {
        for x in 850..854 {
            grid.set((x, y), 0, 0, false);
        }
    }
    let (house, piece) = (1, 2);
    // A house 48 meters by 24, its middle 12 meters east of where it stands.
    grid.covers
        .insert(house, Covers([-12.0, -12.0], [36.0, 12.0]));
    grid.covers
        .insert(piece, Covers([-12.0, -12.0], [12.0, 12.0]));
    let turned = |degrees: f32| {
        let half = -degrees.to_radians() / 2.0;
        pyreal_primitives::Quat::new(cosf(half), 0.0, 0.0, sinf(half))
    };
    // Landblock (102, 102) starts at landcell 816.
    grid.stand_building((102, 102), house, (96.0, 96.0), turned(0.0));
    grid.stand_building((103, 102), house, (96.0, 96.0), turned(90.0));
    // A row of pieces from two landcells west of the water to two east of it, and one standing elsewhere.
    for x in 0..8 {
        #[allow(clippy::cast_precision_loss)] // LINT-OK: under eight.
        let at = (24.0 * x as f32, 120.0);
        grid.stand_building((106, 102), piece, at, turned(0.0));
    }
    grid.stand_building((104, 100), piece, (24.0, 24.0), turned(0.0));
    let ground = grid.footprints(&grid.water_kinds());
    let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    assert!(close(ground[0].middle, [820.5, 820.0]), "{:?}", ground[0]);
    assert!(close(ground[0].half, [1.0, 0.5]), "{:?}", ground[0]);
    // Turned a quarter its own east points north or south, and its middle with it.
    assert!(
        (ground[1].middle[0] - 828.0).abs() < 1e-3,
        "{:?}",
        ground[1]
    );
    assert!((ground[1].middle[1] - 820.0).abs() > 0.4, "{:?}", ground[1]);
    assert!(ground[1].east[0].abs() < 1e-3, "{:?}", ground[1]);
    assert!(!ground[0].over_water && !ground[1].over_water);
    let bridge: Vec<bool> = ground[2..10].iter().map(|b| b.over_water).collect();
    // Landcells 848 to 855, the water 850 to 853: a piece on each bank is part of it.
    let want = [false, true, true, true, true, true, true, false];
    assert_eq!(bridge, want);
    assert!(!ground[10].over_water, "one standing apart is not");
}

/// FNV-1a over the pixels' red, green and blue.
fn rgb_hash(p: &Pixels) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for px in p.bgra.as_chunks::<4>().0 {
        for b in [px[2], px[1], px[0]] {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// The later data draws Dereth's pictures to the byte once the grid is drawn on them.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_retail_data_draws_dereth_s_pictures_to_the_byte() {
    let store = Arc::new(pyreal_dat::testing::open_store().expect("the retail dats"));
    let built = MapBuild::start(store, false)
        .wait()
        .expect("the map builds");
    let gridded = |side: usize, at, size| {
        let sheet = draw::Sheet {
            grid: true,
            ..built.map.sheet(side)
        };
        rgb_hash(&rows::window(&sheet, at, size))
    };
    assert_eq!(
        gridded(SIDE * FINE, (23 * TILE, 10 * TILE), (TILE, TILE)),
        0x0ef3_3bcd_23ce_9a95
    );
    let whole = gridded(OVERVIEW, (0, 0), (OVERVIEW, OVERVIEW));
    assert_eq!(whole, 0x7d0f_6c70_a823_b7a4);
}

/// How long the map takes to build from each data set there is, and what it leaves out; with
/// `PYREAL_WORLD_MAP_OUT` set, each overview is written there as a PNG.
#[test]
#[ignore = "an instrument: reads $PYREAL_TEST_DAT_DIR and $PYREAL_TEST_PRETOD_DAT_DIR"]
fn instrument_world_map_timings() {
    use std::time::Instant;
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut sets = Vec::new();
    if let Some(store) = pyreal_dat::testing::open_store() {
        sets.push(("modern", store));
    }
    if pyreal_dat::testing::classic_shortfall().is_none() {
        sets.push(("classic", pyreal_dat::testing::open_classic_store_or_fail()));
    }
    assert!(!sets.is_empty(), "no data set to time");
    for (label, store) in sets {
        let store = Arc::new(store);
        let t = Instant::now();
        let built = MapBuild::start(Arc::clone(&store), true)
            .wait()
            .expect("the map builds");
        let first = ms(t);
        let t = Instant::now();
        let mut grid = MapGrid::read(&store).expect("read");
        let read = ms(t);
        let t = Instant::now();
        let dropped = grid.drop_placeholder_land();
        let placeholders = ms(t);
        let water = grid.water_kinds();
        let t = Instant::now();
        let distance = grid.shore_distance(&water);
        let shore = ms(t);
        let t = Instant::now();
        let light = grid.shading();
        let shading = ms(t);
        let blocks = grid.blocks;
        let map = WorldMap::new(grid, water, &distance, &light);
        let t = Instant::now();
        let overview = map.overview();
        let whole = ms(t);
        assert_eq!(overview, built.overview.clone().expect("overview"));
        let mut tiles = Vec::new();
        for (times, col, row) in [(1, 7, 5), (1, 8, 3), (FINE, 23, 10), (FINE, 21, 17)] {
            let t = Instant::now();
            std::hint::black_box(map.tile(times, (col, row)));
            tiles.push(format!("{times}-{col}-{row} {:.1}", ms(t)));
        }
        let t = Instant::now();
        let serial: Vec<u8> = (0..TILE)
            .flat_map(|r| {
                let mut row = vec![0; TILE * 4];
                map.sheet(SIDE).draw_row(5 * TILE + r, 7 * TILE, &mut row);
                row
            })
            .collect();
        let tile_serial = ms(t);
        assert_eq!(serial, map.tile(1, (7, 5)).bgra);
        eprintln!(
            "{label}: {} landblocks; first overview {first:.0} ms (read {read:.0}, placeholders \
             {placeholders:.0}, shore {shore:.0}, shading {shading:.0}, overview {whole:.0}); \
             tiles ms {tiles:?}, 1-7-5 on one thread {tile_serial:.1}; tile 3-23-10 {:#x}",
            blocks,
            rgb_hash(&map.tile(FINE, (23, 10)))
        );
        for d in &dropped {
            eprintln!("  left out {d:?}");
        }
        if let Some(dir) = std::env::var_os("PYREAL_WORLD_MAP_OUT") {
            let path = std::path::Path::new(&dir).join(format!("world-map-{label}.png"));
            let file = std::fs::File::create(&path).expect("the PNG");
            let mut png = png::Encoder::new(
                std::io::BufWriter::new(file),
                overview.width,
                overview.height,
            );
            png.set_color(png::ColorType::Rgb);
            let rgb: Vec<u8> = overview
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            png.write_header()
                .and_then(|mut w| w.write_image_data(&rgb))
                .expect("written");
            eprintln!("  wrote {}", path.display());
        }
    }
}

/// The grid an even step to both sides of the picture as well as in it: the lines a map carries
/// over the ocean past its edges go on from the picture's own.
#[test]
fn the_grid_s_lines_go_on_past_the_picture_at_the_same_step() {
    #[allow(clippy::cast_precision_loss)] // LINT-OK: the picture's side.
    let side = SIDE as f32;
    for (rows, origin) in [(false, 3060.0), (true, 3063.0)] {
        let lines = grid_lines(rows, -2.0 * side, 3.0 * side);
        assert!(lines.windows(2).all(|w| (w[1] - w[0] - 150.0).abs() < 0.01));
        assert!(lines.contains(&origin));
        assert!(lines[0] < 150.0 - 2.0 * side && *lines.last().unwrap() >= 3.0 * side - 150.0);
        let within = grid_lines(rows, 0.0, side);
        assert_eq!(
            within.len(),
            lines.iter().filter(|l| **l >= 0.0 && **l < side).count()
        );
    }
}
