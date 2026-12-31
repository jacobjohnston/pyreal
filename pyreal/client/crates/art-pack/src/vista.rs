//! A room seen through a pane (a glTF material's `extras.vista`): a flat opening that shows a space
//! standing deep behind it, each eye seeing round its corners, traced from what is said here and
//! from no mesh. Places are metres in the pane's own frame: across it, up, and in behind it.

use serde_json::Value;

/// The most tiles, solids and lights a vista may hold.
pub const MOST_TILES: usize = 8;
pub const MOST_SOLIDS: usize = 24;
pub const MOST_LIGHTS: usize = 4;

/// Which part of the vista's picture covers a face, and its colour's tint (0 to 2, linear).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cover {
    pub tile: u8,
    pub tint: [f32; 3],
}

/// A part of the picture (left, top, width, height in parts of it) and the metres it covers,
/// repeated mirrored so its edges meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub rect: [f32; 4],
    pub size: [f32; 2],
}

/// The room itself: level walls to its eaves, sloping in to a flat ceiling `ridge` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub width: f32,
    pub depth: f32,
    pub floor: f32,
    pub eaves: f32,
    pub ceiling: f32,
    pub ridge: f32,
    pub walls: Cover,
    pub ground: Cover,
}

/// A block standing in the room: `at` the middle of its foot, `size` across, up and in, its top
/// `taper` of its foot's breadth (0 a point), turned `turn` degrees about its upright axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub taper: f32,
    pub turn: f32,
    pub cover: Cover,
    /// Cut crystal glowing in its tint, in place of a tile; it throws no shadow.
    pub crystal: bool,
}

/// A light in the room, `colour` its strength a metre off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub at: [f32; 3],
    pub colour: [f32; 3],
    /// Square metres its falloff is softened by.
    pub soft: f32,
    /// How far it swells and sinks, in parts of itself.
    pub beat: f32,
    /// How much of it the dusty air shows.
    pub air: f32,
    /// Whether the solids shade it.
    pub shadows: bool,
    /// A shaft falling straight down.
    pub shaft: bool,
}

/// A room seen through a pane.
#[derive(Debug, Clone, PartialEq)]
pub struct Vista {
    /// Where the pane's own picture lies: its left and foot, its width and height.
    pub pane: [f32; 4],
    pub tiles: Vec<Tile>,
    pub room: Room,
    pub solids: Vec<Solid>,
    pub lights: Vec<Light>,
    /// The light everywhere in it.
    pub ambient: [f32; 3],
    pub brightness: f32,
}

/// The `N` numbers at `key`, `default` where it names none.
fn numbers<const N: usize>(
    v: &Value,
    key: &str,
    default: Option<[f32; N]>,
) -> Result<[f32; N], String> {
    let Some(x) = v.get(key) else {
        return default.ok_or_else(|| format!("vista: no {key}"));
    };
    let one = |x: &Value| {
        #[allow(clippy::cast_possible_truncation)] // a model's own numbers, read as f32 on purpose
        x.as_f64()
            .map(|x| x as f32)
            .filter(|x| x.is_finite() && x.abs() < 1000.0)
    };
    let list = match x.as_array() {
        Some(l) => l.iter().map(one).collect::<Option<Vec<_>>>(),
        None => one(x).map(|x| vec![x]),
    };
    list.and_then(|l| l.try_into().ok())
        .ok_or_else(|| format!("vista: {key} {x} is not {N} number(s)"))
}

fn number(v: &Value, key: &str, default: Option<f32>) -> Result<f32, String> {
    numbers(v, key, default.map(|d| [d])).map(|[x]| x)
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The list at `key`, at most `most` long; empty where it names none.
fn list<T>(
    v: &Value,
    key: &str,
    most: usize,
    read: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let Some(l) = v.get(key) else {
        return Ok(Vec::new());
    };
    let l = l
        .as_array()
        .ok_or_else(|| format!("vista: {key} is not a list"))?;
    if l.len() > most {
        return Err(format!("vista: {} {key}, over {most}", l.len()));
    }
    l.iter().map(read).collect()
}

impl Vista {
    /// The vista `v` (`extras.vista`) says.
    ///
    /// # Errors
    /// It names no room, or a number, tile or count that can't be.
    pub fn read(v: &Value) -> Result<Self, String> {
        let tiles = list(v, "tiles", MOST_TILES, |t| {
            Ok(Tile {
                rect: numbers(t, "rect", Some([0.0, 0.0, 1.0, 1.0]))?,
                size: numbers(t, "size", None)?,
            })
        })?;
        if tiles.is_empty() || tiles.iter().any(|t| t.size.iter().any(|s| *s < 0.01)) {
            return Err("vista: no tiles, or one of no size".to_owned());
        }
        let cover = |v: &Value, tile: &str, tint: &str| {
            let k = v.get(tile).map_or(Some(0), Value::as_u64);
            let tile = k
                .and_then(|k| u8::try_from(k).ok())
                .filter(|k| usize::from(*k) < tiles.len())
                .ok_or_else(|| format!("vista: {tile} names no tile"))?;
            Ok::<_, String>(Cover {
                tile,
                tint: numbers(v, tint, Some([1.0; 3]))?.map(|c: f32| c.clamp(0.0, 2.0)),
            })
        };
        let r = v.get("room").ok_or("vista: no room")?;
        let floor = number(r, "floor", Some(0.0))?;
        let ceiling = number(r, "ceiling", None)?;
        let width = number(r, "width", None)?;
        let room = Room {
            width,
            depth: number(r, "depth", None)?,
            floor,
            ceiling,
            eaves: number(r, "eaves", Some(ceiling))?.clamp(floor, ceiling),
            ridge: number(r, "ridge", Some(width))?.clamp(0.0, width),
            walls: cover(r, "walls", "walls_tint")?,
            ground: cover(r, "ground", "ground_tint")?,
        };
        if room.width < 0.1 || room.depth < 0.1 || room.ceiling < room.floor + 0.1 {
            return Err("vista: its room has no size".to_owned());
        }
        let solids = list(v, "solids", MOST_SOLIDS, |s| {
            let size: [f32; 3] = numbers(s, "size", None)?;
            if size.iter().any(|x| *x < 0.001) {
                return Err("vista: a solid of no size".to_owned());
            }
            Ok(Solid {
                at: numbers(s, "at", None)?,
                size,
                taper: number(s, "taper", Some(1.0))?.clamp(0.0, 1.0),
                turn: number(s, "turn", Some(0.0))?,
                cover: cover(s, "tile", "tint")?,
                crystal: flag(s, "crystal"),
            })
        })?;
        let lights = list(v, "lights", MOST_LIGHTS, |l| {
            Ok(Light {
                at: numbers(l, "at", None)?,
                colour: numbers(l, "colour", None)?.map(|c: f32| c.max(0.0)),
                soft: number(l, "soft", Some(0.5))?.max(0.01),
                beat: number(l, "beat", Some(0.0))?.clamp(0.0, 1.0),
                air: number(l, "air", Some(0.0))?.max(0.0),
                shadows: flag(l, "shadows"),
                shaft: flag(l, "shaft"),
            })
        })?;
        let pane: [f32; 4] = numbers(v, "pane", None)?;
        if pane[2] < 0.01 || pane[3] < 0.01 {
            return Err("vista: a pane of no size".to_owned());
        }
        Ok(Self {
            pane,
            tiles,
            room,
            solids,
            lights,
            ambient: numbers(v, "ambient", Some([0.05; 3]))?.map(|c: f32| c.max(0.0)),
            brightness: number(v, "brightness", Some(1.0))?.clamp(0.0, 4.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hall() -> Value {
        json!({
            "pane": [-0.5, 0.0, 1.0, 2.0],
            "tiles": [{"size": [1.0, 1.0]}, {"rect": [0.5, 0.0, 0.5, 0.5], "size": [2.0, 1.0]}],
            "room": {"width": 3.0, "depth": 6.0, "ceiling": 3.0, "ground": 1},
            "solids": [{"at": [0.0, 0.0, 4.0], "size": [1.0, 1.0, 0.5], "tint": [0.5, 9.0, 1.0]}],
            "lights": [{"at": [0.0, 2.0, 4.0], "colour": [1.0, 0.5, 0.5], "shadows": true}]
        })
    }

    #[test]
    fn a_vista_reads_what_it_says_and_takes_the_rest_plain() {
        let v = Vista::read(&hall()).expect("reads");
        // A room naming no eaves has upright walls and a flat ceiling.
        assert_eq!((v.room.eaves, v.room.ridge), (3.0, 3.0));
        assert_eq!((v.room.walls.tile, v.room.ground.tile), (0, 1));
        assert_eq!(v.solids[0].cover.tint, [0.5, 2.0, 1.0]);
        assert_eq!((v.solids[0].taper, v.solids[0].crystal), (1.0, false));
        assert!(v.lights[0].shadows && !v.lights[0].shaft);
        assert_eq!(v.brightness, 1.0);
    }

    #[test]
    fn a_vista_that_cannot_be_is_refused() {
        let broken = |f: &dyn Fn(&mut Value)| {
            let mut v = hall();
            f(&mut v);
            Vista::read(&v).is_err()
        };
        assert!(broken(&|v| v["room"]["ground"] = json!(2)));
        assert!(broken(&|v| v["room"]["depth"] = json!(0)));
        assert!(broken(&|v| v["pane"] = json!([0, 0, 1])));
        assert!(broken(&|v| v["tiles"] = json!([])));
        assert!(broken(&|v| v["solids"][0]["size"] = json!([1, 0, 1])));
        assert!(broken(
            &|v| v["lights"] = json!(vec![v["lights"][0].clone(); MOST_LIGHTS + 1])
        ));
        assert!(broken(&|v| v["solids"][0]["at"] = json!(["a", 0, 0])));
    }
}
