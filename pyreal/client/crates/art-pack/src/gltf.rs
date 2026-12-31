//! glTF 2.0 models, read into the triangles and materials an art pack draws.
//!
//! What is read: the default scene's nodes and their transforms, triangle primitives, their
//! positions, normals, tangents, first texture coordinates, first colours and indices, and their
//! metallic-roughness materials (base colour, normal, metallic-roughness and occlusion pictures,
//! their factors, the alpha mode and whether both faces are drawn). Buffers and pictures are files
//! beside the model. Anything else a model needs (embedded or binary buffers, sparse accessors,
//! other primitive modes, a second set of texture coordinates) refuses the model, so a pack never
//! draws half of one.
//!
//! glTF's height is its second axis and the world's its third: every position and direction is
//! turned onto the world's axes as it is read, so a model exported upright from a modelling tool
//! stands upright.

use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use pyreal_assets::art_pack::Mirror;

use crate::vista::Vista;
use pyreal_primitives::DataId;
use serde_json::Value;

use crate::skin::{Channel, ChannelPath, Clip, Interpolation, RigNode};

/// The most node instances a model's tree is walked through.
const MAX_NODE_VISITS: usize = 1 << 16;

/// The floats of one vertex: position (3), normal (3), tangent and its handedness (4), texture
/// coordinates (2) and colour (4).
pub const VERTEX_FLOATS: usize = 16;

/// One part of a model: triangles of one material, in the model's own space with height on the
/// third axis, counter-clockwise seen from the front.
#[derive(Debug, Clone, PartialEq)]
pub struct Primitive {
    /// [`VERTEX_FLOATS`] floats a vertex.
    pub vertices: Vec<f32>,
    /// Three a triangle.
    pub indices: Vec<u32>,
    /// How it is drawn.
    pub material: Material,
    /// The names of the nodes it hangs under, its own first; a node without one is left out.
    pub under: Vec<String>,
}

/// A metallic-roughness material, its pictures named by path relative to the pack.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The base colour factor, linear, with alpha.
    pub base_color: [f32; 4],
    /// The base colour picture.
    pub base_color_image: Option<String>,
    /// The tangent-space normal picture.
    pub normal_image: Option<String>,
    /// The normal picture's strength.
    pub normal_scale: f32,
    /// The metallic-roughness picture: roughness in green, metalness in blue.
    pub metal_rough_image: Option<String>,
    /// The metalness factor.
    pub metallic: f32,
    /// The roughness factor.
    pub roughness: f32,
    /// The occlusion picture: occlusion in red.
    pub occlusion_image: Option<String>,
    /// The occlusion's strength.
    pub occlusion_strength: f32,
    /// The alpha a pixel is cut below, for a cut-out material.
    pub alpha_cutoff: Option<f32>,
    /// Whether both faces are drawn.
    pub double_sided: bool,
    /// How brightly it glows in its own colour, 0 to 1: the largest part of glTF's `emissiveFactor`,
    /// 1 where it names an `emissiveTexture` and no factor.
    pub emissive: f32,
    /// Where it glows (`emissiveTexture`): its brightest of red, green and blue, white glowing by
    /// all of [`Self::emissive`] and black not at all.
    pub emissive_image: Option<String>,
    /// Drawn with the setup's own retail surface instead of its own pictures.
    pub retail: Option<RetailSurface>,
    /// A liquid that moves (`extras.brew`).
    pub brew: Option<Brew>,
    /// A glow that blinks (`extras.blink`).
    pub blink: Option<Blink>,
    /// A picture that runs on, as a lava fall's does: its repeats a second across and down
    /// (`extras.scroll`).
    pub scroll: Option<[f32; 2]>,
    /// Still water, drawn as a fountain's basin is (`extras.pool`).
    pub pool: bool,
    /// The height picture its relief is drawn from, height in red (`extras.height`, a texture
    /// reference as glTF's own).
    pub height_image: Option<String>,
    /// Laid over a surface where its vertices' colour alpha says, its highest first
    /// (`extras.coverage`).
    pub coverage: bool,
    /// A mirror of what stands round it (`extras.mirror`, `"tinted"` or `"plain"`), blurred by its
    /// roughness; a perfect mirror where its material names no `roughnessFactor`.
    pub mirror: Option<Mirror>,
    /// A room seen through it (`extras.vista`).
    pub vista: Option<Box<VistaPane>>,
}

/// A room seen through a pane (a material's `extras.vista`): the room, the picture its tiles are
/// parts of (`picture`, a texture reference as glTF's own) and that picture's normals (`normal`).
#[derive(Debug, Clone, PartialEq)]
pub struct VistaPane {
    pub room: Vista,
    pub picture: Option<String>,
    pub normal: Option<String>,
}

/// A liquid that moves (a material's `extras.brew`): how fast its picture swirls, how hard it
/// boils (bubbles rising and bursting), and the seconds its colour takes to turn once through the
/// rainbow (0 for never).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Brew {
    pub swirl: f32,
    pub boil: f32,
    pub rainbow: f32,
}

/// A glow that blinks (a material's `extras.blink`), as a sign's bulbs do: the seconds of one blink,
/// where in it this material starts (0 to 1, so bulbs a third apart chase), and the share of it lit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Blink {
    pub period: f32,
    pub phase: f32,
    pub on: f32,
}

/// The blink a material's `extras` name, if any: none quicker than a tenth of a second.
fn blink_of(extras: Option<&Value>) -> Option<Blink> {
    let b = extras?.get("blink")?;
    let period = num(b, "period", 1.0);
    (period >= 0.1).then(|| Blink {
        period: period.min(60.0),
        phase: num(b, "phase", 0.0).rem_euclid(1.0),
        on: num(b, "on", 0.5).clamp(0.05, 0.95),
    })
}

/// The scroll a material's `extras` name, if any, held to four repeats a second: none still.
fn scroll_of(extras: Option<&Value>) -> Option<[f32; 2]> {
    floats::<2>(extras?, "scroll")
        .map(|s| s.map(|x| x.clamp(-4.0, 4.0)))
        .filter(|s| s.iter().any(|&x| x != 0.0))
}

/// The brew a material's `extras` name, if any.
fn brew_of(extras: Option<&Value>) -> Option<Brew> {
    let b = extras?.get("brew")?;
    let rainbow = num(b, "rainbow", 0.0);
    Some(Brew {
        swirl: num(b, "swirl", 0.0).clamp(0.0, 4.0),
        boil: num(b, "boil", 0.0).clamp(0.0, 1.0),
        rainbow: if rainbow >= 1.0 {
            rainbow.min(600.0)
        } else {
            0.0
        },
    })
}

/// A body's primitive drawn with its setup's own retail surface, so it keeps the object's colour
/// or picture: the surface at `surface` on the part at `part` (`extras.retail_surface`,
/// `extras.retail_part`), or any retail surface by its id (`extras.retail_surface_id`, "0x08..."),
/// made of what [`Self::matter`] says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetailSurface {
    pub part: u16,
    pub surface: u16,
    pub id: Option<u32>,
    pub matter: SkinMatter,
}

/// What a body's retail surface is made of (its material's `extras`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinMatter {
    /// Clear in the surface's colour, this share of the world behind seen through (`clear`).
    pub clear: Option<f32>,
    /// Its index of refraction where clear (`refraction`).
    pub refraction: f32,
    /// How smooth it is, 0 to 1 (`gloss`).
    pub gloss: Option<f32>,
    /// How much of its colour it gives off by itself (`glow`), in place of the surface's own
    /// luminosity; none keeps the surface's.
    pub glow: Option<f32>,
    /// Opaque, drawn before the clear parts so they bend it (`solid`).
    pub solid: bool,
    /// A cut gem's sparkle where clear, 0 to 2 (`sparkle`).
    pub sparkle: f32,
    /// A sugar coating where clear, 0 to 1 (`sugar`), in place of a sparkle.
    pub sugar: f32,
    /// The colour it is drawn in instead of the surface's pictures, linear; none keeps them.
    pub colour: Option<[f32; 3]>,
}

impl Default for SkinMatter {
    fn default() -> Self {
        Self {
            clear: None,
            refraction: 1.33,
            gloss: None,
            glow: None,
            solid: false,
            sparkle: 0.0,
            sugar: 0.0,
            colour: None,
        }
    }
}

/// The retail surface a material's `extras` bind it to, if any.
fn retail_of(extras: Option<&Value>) -> Option<RetailSurface> {
    let e = extras?;
    let index = |key: &str| {
        e.get(key)
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
    };
    let id = e
        .get("retail_surface_id")
        .and_then(Value::as_str)
        .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .filter(|v| v >> 24 == 0x08);
    let surface = match index("retail_surface") {
        Some(s) => s,
        None => {
            id?;
            0
        }
    };
    let share = |key: &str| {
        e.get(key)
            .and_then(Value::as_f64)
            .map(|v| {
                #[allow(clippy::cast_possible_truncation)] // a model's own small number
                let v = v as f32;
                v
            })
            .filter(|v| v.is_finite())
    };
    Some(RetailSurface {
        part: index("retail_part").unwrap_or(0),
        surface,
        id,
        matter: SkinMatter::of(
            share,
            e.get("solid").and_then(Value::as_bool).unwrap_or(false),
        ),
    })
}

impl SkinMatter {
    /// The matter `word` names (`clear`, `refraction`, `gloss`, `glow`, `sparkle`, `sugar`), each
    /// kept in its range.
    pub fn of(word: impl Fn(&str) -> Option<f32>, solid: bool) -> Self {
        let d = Self::default();
        Self {
            clear: word("clear").map(|c| c.clamp(0.0, 1.0)),
            refraction: word("refraction").map_or(d.refraction, |r| r.clamp(1.0, 3.0)),
            gloss: word("gloss").map(|g| g.clamp(0.0, 1.0)),
            glow: word("glow").map(|g| g.clamp(0.0, 8.0)),
            solid,
            sparkle: word("sparkle").map_or(0.0, |s| s.clamp(0.0, 2.0)),
            sugar: word("sugar").map_or(0.0, |s| s.clamp(0.0, 1.0)),
            colour: None,
        }
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [1.0; 4],
            base_color_image: None,
            normal_image: None,
            normal_scale: 1.0,
            metal_rough_image: None,
            metallic: 1.0,
            roughness: 1.0,
            occlusion_image: None,
            occlusion_strength: 1.0,
            alpha_cutoff: None,
            double_sided: false,
            emissive: 0.0,
            emissive_image: None,
            retail: None,
            brew: None,
            blink: None,
            scroll: None,
            pool: false,
            height_image: None,
            coverage: false,
            mirror: None,
            vista: None,
        }
    }
}

/// Why a model could not be read, as a sentence.
pub type Refusal = String;

/// The path of `uri` beside the model at `at` (both relative to the pack, `/` between parts):
/// percent escapes decoded, `.` and `..` resolved, and refused when it climbs out of the pack.
///
/// # Errors
/// A `data:` URI, or a path that climbs out of the pack.
pub fn beside(at: &str, uri: &str) -> Result<String, Refusal> {
    if uri.starts_with("data:") {
        return Err(format!("{at}: embedded data ({:.24}...) is not read", uri));
    }
    let mut decoded = Vec::with_capacity(uri.len());
    let bytes = uri.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&uri[i + 1..i + 3], 16) {
                decoded.push(b);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let uri = String::from_utf8(decoded).map_err(|_| format!("{at}: {uri:?} is not UTF-8"))?;
    let mut parts: Vec<&str> = at.split('/').collect();
    parts.pop();
    for part in uri.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(format!("{at}: {uri:?} climbs out of the pack"));
                }
            }
            p => parts.push(p),
        }
    }
    Ok(parts.join("/"))
}

/// A fountain's own water (`extras.fountain` on the glTF document): where its streams leave
/// and how fast, and the level water they fall into. Model space, height up, metres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fountain {
    /// Each spout: where its stream leaves and the stream's speed there.
    pub spouts: Vec<(Vec3, Vec3)>,
    /// Each basin's water: its corners' least and greatest across, and its height.
    pub pools: Vec<(Vec2, Vec2, f32)>,
    /// The colour its streams lean toward, linear red, green and blue, 0 to 1; none for clear.
    pub tint: Option<Vec3>,
}

/// The fountain the glTF text `json` names (`extras.fountain`), its numbers in glTF's axes:
/// `spouts` as `[x, y, z, vx, vy, vz]`, `pools` as `[x0, z0, x1, z1, y]` and `tint` as `[r, g, b]`;
/// none when it names none or nothing that reads.
#[must_use]
pub fn fountain(json: &[u8]) -> Option<Fountain> {
    let doc: Value = serde_json::from_slice(json).ok()?;
    let f = doc.get("extras")?.get("fountain")?;
    let rows = |key: &str, n: usize| -> Vec<Vec<f32>> {
        f.get(key)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(|r| {
                #[allow(clippy::cast_possible_truncation)] // metres
                let r: Vec<f32> = r
                    .as_array()?
                    .iter()
                    .filter_map(|x| x.as_f64().map(|x| x as f32))
                    .collect();
                (r.len() == n && r.iter().all(|x| x.is_finite())).then_some(r)
            })
            .collect()
    };
    let spouts: Vec<(Vec3, Vec3)> = rows("spouts", 6)
        .into_iter()
        .map(|r| {
            (
                upright(Vec3::new(r[0], r[1], r[2])),
                upright(Vec3::new(r[3], r[4], r[5])),
            )
        })
        .collect();
    let pools: Vec<(Vec2, Vec2, f32)> = rows("pools", 5)
        .into_iter()
        .map(|r| {
            let (a, b) = (
                upright(Vec3::new(r[0], 0.0, r[1])),
                upright(Vec3::new(r[2], 0.0, r[3])),
            );
            (
                a.truncate().min(b.truncate()),
                a.truncate().max(b.truncate()),
                r[4],
            )
        })
        .collect();
    let tint = floats::<3>(f, "tint").map(|c| Vec3::from(c).clamp(Vec3::ZERO, Vec3::ONE));
    (!spouts.is_empty() || !pools.is_empty()).then_some(Fountain {
        spouts,
        pools,
        tint,
    })
}

/// The world's axes from glTF's: height from the second axis onto the third.
fn upright(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

fn num(v: &Value, key: &str, default: f32) -> f32 {
    #[allow(clippy::cast_possible_truncation)] // a model's own numbers, read as f32 on purpose
    v.get(key)
        .and_then(Value::as_f64)
        .map_or(default, |x| x as f32)
}

fn index(v: &Value, key: &str) -> Option<usize> {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|i| usize::try_from(i).ok())
}

fn floats<const N: usize>(v: &Value, key: &str) -> Option<[f32; N]> {
    let a = v.get(key)?.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(a) {
        #[allow(clippy::cast_possible_truncation)] // a model's own numbers
        {
            *o = x.as_f64()? as f32;
        }
    }
    Some(out)
}

/// One accessor's elements, each widened to floats (integers normalised where the accessor
/// says so).
struct Accessor {
    count: usize,
    width: usize,
    values: Vec<f32>,
}

fn component_size(kind: u64) -> Option<usize> {
    match kind {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    }
}

#[allow(clippy::cast_precision_loss)] // integer components widened to floats
fn component(bytes: &[u8], kind: u64, normalized: bool) -> f32 {
    match kind {
        5120 => {
            let v = f32::from(i8::from_le_bytes([bytes[0]]));
            if normalized {
                (v / 127.0).max(-1.0)
            } else {
                v
            }
        }
        5121 => {
            let v = f32::from(bytes[0]);
            if normalized {
                v / 255.0
            } else {
                v
            }
        }
        5122 => {
            let v = f32::from(i16::from_le_bytes([bytes[0], bytes[1]]));
            if normalized {
                (v / 32767.0).max(-1.0)
            } else {
                v
            }
        }
        5123 => {
            let v = f32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
            if normalized {
                v / 65535.0
            } else {
                v
            }
        }
        5125 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
        _ => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
    }
}

/// The accessor `i`'s elements, and their indices when they are unsigned integers.
fn accessor(
    doc: &Value,
    buffers: &[Vec<u8>],
    i: usize,
) -> Result<(Accessor, Option<Vec<u32>>), Refusal> {
    let a = doc
        .get("accessors")
        .and_then(|l| l.get(i))
        .ok_or_else(|| format!("no accessor {i}"))?;
    if a.get("sparse").is_some() {
        return Err(format!("accessor {i} is sparse, which is not read"));
    }
    let count = index(a, "count").ok_or_else(|| format!("accessor {i} has no count"))?;
    let kind = a
        .get("componentType")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("accessor {i} has no component type"))?;
    let size =
        component_size(kind).ok_or_else(|| format!("accessor {i}: component type {kind}"))?;
    let width = match a.get("type").and_then(Value::as_str) {
        Some("SCALAR") => 1,
        Some("VEC2") => 2,
        Some("VEC3") => 3,
        Some("VEC4") => 4,
        Some("MAT4") => 16,
        other => return Err(format!("accessor {i}: type {other:?} is not read")),
    };
    let normalized = a
        .get("normalized")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let view_index = index(a, "bufferView").ok_or_else(|| format!("accessor {i} has no data"))?;
    let view = doc
        .get("bufferViews")
        .and_then(|l| l.get(view_index))
        .ok_or_else(|| format!("no buffer view {view_index}"))?;
    let buffer = buffers
        .get(index(view, "buffer").unwrap_or(usize::MAX))
        .ok_or_else(|| format!("buffer view {view_index} names no buffer"))?;
    let element = size * width;
    let stride = index(view, "byteStride").unwrap_or(element).max(element);
    let length = index(view, "byteLength")
        .ok_or_else(|| format!("buffer view {view_index} has no length"))?;
    let view_start = index(view, "byteOffset").unwrap_or(0);
    // Offsets and counts too large to add up reach past any buffer.
    let start = view_start.checked_add(index(a, "byteOffset").unwrap_or(0));
    let view_end = view_start.checked_add(length);
    let end = match (start, count) {
        (start, 0) => start,
        (start, n) => stride
            .checked_mul(n - 1)
            .and_then(|b| b.checked_add(element))
            .and_then(|b| start?.checked_add(b)),
    };
    let (Some(start), Some(view_end), Some(end)) = (start, view_end, end) else {
        return Err(format!("accessor {i} reaches past its buffer"));
    };
    if end > view_end || view_end > buffer.len() {
        return Err(format!("accessor {i} reaches past its buffer"));
    }
    let mut values = Vec::with_capacity(count * width);
    let integers = matches!(kind, 5121 | 5123 | 5125) && !normalized;
    let mut ints = integers.then(|| Vec::with_capacity(count * width));
    for e in 0..count {
        let at = start + e * stride;
        for c in 0..width {
            let b = &buffer[at + c * size..at + (c + 1) * size];
            values.push(component(b, kind, normalized));
            if let Some(ints) = ints.as_mut() {
                ints.push(match size {
                    1 => u32::from(b[0]),
                    2 => u32::from(u16::from_le_bytes([b[0], b[1]])),
                    _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                });
            }
        }
    }
    Ok((
        Accessor {
            count,
            width,
            values,
        },
        ints,
    ))
}

/// The local transform of `node`.
fn local(node: &Value) -> Mat4 {
    if let Some(m) = floats::<16>(node, "matrix") {
        return Mat4::from_cols_array(&m);
    }
    let t = floats::<3>(node, "translation").map_or(Vec3::ZERO, Vec3::from);
    let r =
        floats::<4>(node, "rotation").map_or(Quat::IDENTITY, |q| Quat::from_array(q).normalize());
    let s = floats::<3>(node, "scale").map_or(Vec3::ONE, Vec3::from);
    Mat4::from_scale_rotation_translation(s, r, t)
}

/// The picture a texture reference names, as a path relative to the pack.
fn picture(doc: &Value, at: &str, reference: Option<&Value>) -> Result<Option<String>, Refusal> {
    let Some(r) = reference else {
        return Ok(None);
    };
    if index(r, "texCoord").unwrap_or(0) != 0 {
        return Err(format!(
            "{at}: a picture on the second texture coordinates is not read"
        ));
    }
    let t = index(r, "index").ok_or_else(|| format!("{at}: a texture reference names nothing"))?;
    let source = doc
        .get("textures")
        .and_then(|l| l.get(t))
        .and_then(|t| index(t, "source"))
        .ok_or_else(|| format!("{at}: texture {t} names no picture"))?;
    let uri = doc
        .get("images")
        .and_then(|l| l.get(source))
        .and_then(|i| i.get("uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{at}: picture {source} is not a file beside the model"))?;
    beside(at, uri).map(Some)
}

fn material(doc: &Value, at: &str, i: Option<usize>) -> Result<Material, Refusal> {
    let Some(i) = i else {
        return Ok(Material::default());
    };
    let m = doc
        .get("materials")
        .and_then(|l| l.get(i))
        .ok_or_else(|| format!("{at}: no material {i}"))?;
    let pbr = m.get("pbrMetallicRoughness");
    let empty = Value::Null;
    let pbr_v = pbr.unwrap_or(&empty);
    let normal = m.get("normalTexture");
    let occlusion = m.get("occlusionTexture");
    let mirror = mirror_of(m.get("extras")).map_err(|e| format!("{at}: material {i}: {e}"))?;
    // A mirror is smooth where it names no roughness.
    let rough = if mirror.is_some() {
        pyreal_assets::art_pack::MIRROR_ROUGHNESS
    } else {
        1.0
    };
    Ok(Material {
        base_color: floats::<4>(pbr_v, "baseColorFactor").unwrap_or([1.0; 4]),
        base_color_image: picture(doc, at, pbr_v.get("baseColorTexture"))?,
        normal_image: picture(doc, at, normal)?,
        normal_scale: normal.map_or(1.0, |n| num(n, "scale", 1.0)),
        metal_rough_image: picture(doc, at, pbr_v.get("metallicRoughnessTexture"))?,
        metallic: num(pbr_v, "metallicFactor", 1.0),
        roughness: num(pbr_v, "roughnessFactor", rough),
        occlusion_image: picture(doc, at, occlusion)?,
        occlusion_strength: occlusion.map_or(1.0, |o| num(o, "strength", 1.0)),
        alpha_cutoff: match m.get("alphaMode").and_then(Value::as_str) {
            Some("MASK") => Some(num(m, "alphaCutoff", 0.5)),
            _ => None,
        },
        double_sided: m
            .get("doubleSided")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        emissive: floats::<3>(m, "emissiveFactor").map_or(
            if m.get("emissiveTexture").is_some() {
                1.0
            } else {
                0.0
            },
            |e| e.into_iter().fold(0.0f32, f32::max).clamp(0.0, 1.0),
        ),
        emissive_image: picture(doc, at, m.get("emissiveTexture"))?,
        retail: retail_of(m.get("extras")),
        brew: brew_of(m.get("extras")),
        blink: blink_of(m.get("extras")),
        scroll: scroll_of(m.get("extras")),
        pool: m
            .get("extras")
            .and_then(|e| e.get("pool"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        height_image: picture(doc, at, m.get("extras").and_then(|e| e.get("height")))?,
        coverage: m
            .get("extras")
            .and_then(|e| e.get("coverage"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        mirror,
        vista: m
            .get("extras")
            .and_then(|e| e.get("vista"))
            .map(|v| {
                Ok::<_, Refusal>(Box::new(VistaPane {
                    room: Vista::read(v).map_err(|e| format!("{at}: material {i}: {e}"))?,
                    picture: picture(doc, at, v.get("picture"))?,
                    normal: picture(doc, at, v.get("normal"))?,
                }))
            })
            .transpose()?,
    })
}

/// The mirror a material's `extras` make it, if any.
fn mirror_of(extras: Option<&Value>) -> Result<Option<Mirror>, Refusal> {
    match extras.and_then(|e| e.get("mirror")) {
        None => Ok(None),
        Some(Value::String(w)) => Mirror::of(w).map(Some),
        Some(v) => Err(format!("mirror {v} is not \"tinted\" or \"plain\"")),
    }
}

/// Tangents for triangles whose model carries none: each vertex's direction of growing first
/// texture coordinate across its triangles, square to its normal, with the handedness of the
/// second.
fn tangents(positions: &[Vec3], normals: &[Vec3], uvs: &[Vec2], indices: &[u32]) -> Vec<Vec4> {
    let n = positions.len();
    let mut tan = vec![Vec3::ZERO; n];
    let mut bit = vec![Vec3::ZERO; n];
    for t in indices.as_chunks::<3>().0.iter() {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        if a >= n || b >= n || c >= n {
            continue;
        }
        let (e1, e2) = (positions[b] - positions[a], positions[c] - positions[a]);
        let (d1, d2) = (uvs[b] - uvs[a], uvs[c] - uvs[a]);
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-12 {
            continue;
        }
        let r = 1.0 / det;
        let s = (e1 * d2.y - e2 * d1.y) * r;
        let u = (e2 * d1.x - e1 * d2.x) * r;
        for v in [a, b, c] {
            tan[v] += s;
            bit[v] += u;
        }
    }
    (0..n)
        .map(|v| {
            let nrm = normals[v];
            let t = (tan[v] - nrm * nrm.dot(tan[v])).normalize_or_zero();
            let t = if t == Vec3::ZERO {
                nrm.any_orthonormal_vector()
            } else {
                t
            };
            let w = if nrm.cross(t).dot(bit[v]) < 0.0 {
                -1.0
            } else {
                1.0
            };
            t.extend(w)
        })
        .collect()
}

/// The glTF text `json` at `at`, and its buffers read through `read`.
fn document(
    json: &[u8],
    at: &str,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Refusal>,
) -> Result<(Value, Vec<Vec<u8>>), Refusal> {
    if json.starts_with(b"glTF") {
        return Err(format!(
            "{at}: a binary glTF is not read; export it as .gltf"
        ));
    }
    let doc: Value = serde_json::from_slice(json).map_err(|e| format!("{at}: not glTF: {e}"))?;
    let version = doc
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !version.starts_with("2.") {
        return Err(format!("{at}: glTF version {version:?}, and 2.0 is read"));
    }
    if let Some(required) = doc.get("extensionsRequired").and_then(Value::as_array) {
        if !required.is_empty() {
            return Err(format!("{at}: needs the extensions {required:?}"));
        }
    }
    let mut buffers = Vec::new();
    for (i, b) in doc
        .get("buffers")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
    {
        let uri = b
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{at}: buffer {i} is not a file beside the model"))?;
        let bytes = read(&beside(at, uri)?)?;
        if bytes.len() < index(b, "byteLength").unwrap_or(0) {
            return Err(format!("{at}: buffer {i} is shorter than it says"));
        }
        buffers.push(bytes);
    }
    Ok((doc, buffers))
}

/// The primitives of the model whose glTF text is `json`, at `at` in the pack, its buffers read
/// through `read` by path relative to the pack.
///
/// # Errors
/// What the model needs that is not read, or a buffer that will not read or is too short.
#[allow(clippy::too_many_lines)] // one pass over the scene's nodes and their primitives
pub fn decode(
    json: &[u8],
    at: &str,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Refusal>,
) -> Result<Vec<Primitive>, Refusal> {
    let (doc, buffers) = document(json, at, read)?;
    let scene = index(&doc, "scene").unwrap_or(0);
    let roots: Vec<usize> = doc
        .get("scenes")
        .and_then(|s| s.get(scene))
        .and_then(|s| s.get("nodes"))
        .and_then(Value::as_array)
        .map(|n| {
            n.iter()
                .filter_map(|i| i.as_u64().and_then(|i| usize::try_from(i).ok()))
                .collect()
        })
        .unwrap_or_default();
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut stack: Vec<(usize, Mat4, u32, Vec<String>)> = roots
        .into_iter()
        .map(|n| (n, Mat4::IDENTITY, 0, Vec::new()))
        .collect();
    let mut out = Vec::new();
    let mut visits = 0usize;
    while let Some((n, parent, depth, mut under)) = stack.pop() {
        if depth > 64 {
            return Err(format!("{at}: the node tree is deeper than 64"));
        }
        // A graph that names the same children again and again multiplies its paths.
        visits += 1;
        if visits > MAX_NODE_VISITS {
            return Err(format!(
                "{at}: the node tree has more than {MAX_NODE_VISITS} nodes"
            ));
        }
        let node = nodes.get(n).ok_or_else(|| format!("{at}: no node {n}"))?;
        let world = parent * local(node);
        if let Some(name) = node.get("name").and_then(Value::as_str) {
            under.insert(0, name.to_owned());
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for c in children {
                if let Some(c) = c.as_u64().and_then(|c| usize::try_from(c).ok()) {
                    stack.push((c, world, depth + 1, under.clone()));
                }
            }
        }
        let Some(mesh) = index(node, "mesh") else {
            continue;
        };
        let primitives = doc
            .get("meshes")
            .and_then(|m| m.get(mesh))
            .and_then(|m| m.get("primitives"))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{at}: no mesh {mesh}"))?;
        let turn = Mat3::from_mat4(world);
        let normal_turn = turn.inverse().transpose();
        let mirrored = turn.determinant() < 0.0;
        for p in primitives {
            if index(p, "mode").unwrap_or(4) != 4 {
                return Err(format!(
                    "{at}: a primitive that is not triangles is not read"
                ));
            }
            let attrs = p
                .get("attributes")
                .ok_or_else(|| format!("{at}: a primitive with no attributes"))?;
            let read_attr = |name: &str| -> Result<Option<Accessor>, Refusal> {
                index(attrs, name)
                    .map(|i| accessor(&doc, &buffers, i).map(|(a, _)| a))
                    .transpose()
                    .map_err(|e| format!("{at}: {e}"))
            };
            let pos = read_attr("POSITION")?
                .ok_or_else(|| format!("{at}: a primitive with no positions"))?;
            if pos.width != 3 {
                return Err(format!("{at}: positions are not three numbers"));
            }
            let count = pos.count;
            let positions: Vec<Vec3> = pos
                .values
                .as_chunks::<3>()
                .0
                .iter()
                .map(|v| upright(world.transform_point3(Vec3::new(v[0], v[1], v[2]))))
                .collect();
            let indices: Vec<u32> = match index(p, "indices") {
                Some(i) => {
                    let (_, ints) =
                        accessor(&doc, &buffers, i).map_err(|e| format!("{at}: {e}"))?;
                    ints.ok_or_else(|| format!("{at}: indices that are not unsigned integers"))?
                }
                None => (0..u32::try_from(count).unwrap_or(u32::MAX)).collect(),
            };
            if !indices.len().is_multiple_of(3) || indices.iter().any(|i| *i as usize >= count) {
                return Err(format!("{at}: indices that do not make whole triangles"));
            }
            let indices: Vec<u32> = if mirrored {
                indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|t| [t[0], t[2], t[1]])
                    .collect()
            } else {
                indices
            };
            let normals: Vec<Vec3> = match read_attr("NORMAL")? {
                Some(a) if a.width == 3 && a.count == count => a
                    .values
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|v| {
                        upright((normal_turn * Vec3::new(v[0], v[1], v[2])).normalize_or_zero())
                    })
                    .collect(),
                Some(_) => return Err(format!("{at}: normals that do not match the positions")),
                None => {
                    // Flat normals, each vertex taking its last triangle's.
                    let mut n = vec![Vec3::Z; count];
                    for t in indices.as_chunks::<3>().0.iter() {
                        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
                        let f = (positions[b] - positions[a])
                            .cross(positions[c] - positions[a])
                            .normalize_or_zero();
                        for v in [a, b, c] {
                            n[v] = f;
                        }
                    }
                    n
                }
            };
            let uvs: Vec<Vec2> = match read_attr("TEXCOORD_0")? {
                Some(a) if a.width == 2 && a.count == count => a
                    .values
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|v| Vec2::new(v[0], v[1]))
                    .collect(),
                Some(_) => return Err(format!("{at}: texture coordinates that do not match")),
                None => vec![Vec2::ZERO; count],
            };
            let colors: Vec<Vec4> = match read_attr("COLOR_0")? {
                Some(a) if a.width == 4 && a.count == count => a
                    .values
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| Vec4::new(v[0], v[1], v[2], v[3]))
                    .collect(),
                Some(a) if a.width == 3 && a.count == count => a
                    .values
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|v| Vec4::new(v[0], v[1], v[2], 1.0))
                    .collect(),
                Some(_) => return Err(format!("{at}: colors that do not match")),
                None => vec![Vec4::ONE; count],
            };
            let tangents: Vec<Vec4> = match read_attr("TANGENT")? {
                Some(a) if a.width == 4 && a.count == count => a
                    .values
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| {
                        let t = upright((turn * Vec3::new(v[0], v[1], v[2])).normalize_or_zero());
                        t.extend(if mirrored { -v[3] } else { v[3] })
                    })
                    .collect(),
                _ => tangents(&positions, &normals, &uvs, &indices),
            };
            let mut vertices = Vec::with_capacity(count * VERTEX_FLOATS);
            for v in 0..count {
                vertices.extend(positions[v].to_array());
                vertices.extend(normals[v].to_array());
                vertices.extend(tangents[v].to_array());
                vertices.extend(uvs[v].to_array());
                vertices.extend(colors[v].to_array());
            }
            out.push(Primitive {
                vertices,
                indices,
                material: material(&doc, at, index(p, "material"))?,
                under: under.clone(),
            });
        }
    }
    Ok(out)
}

/// Every node of a document's `nodes`, parents before their children, and each one's place there.
fn tree(nodes: &[Value], at: &str) -> Result<(Vec<RigNode>, Vec<u16>), Refusal> {
    if nodes.len() > usize::from(u16::MAX) {
        return Err(format!("{at}: more than {} nodes", u16::MAX));
    }
    // Parents, and an order with each parent before its children.
    let mut parent: Vec<Option<u16>> = vec![None; nodes.len()];
    for (k, n) in nodes.iter().enumerate() {
        for c in n
            .get("children")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let c = c.as_u64().and_then(|c| usize::try_from(c).ok());
            match c.and_then(|c| parent.get_mut(c)) {
                Some(slot) if slot.is_none() => *slot = u16::try_from(k).ok(),
                _ => return Err(format!("{at}: node {k} names a child twice or none")),
            }
        }
    }
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    let mut placed = vec![false; nodes.len()];
    while order.len() < nodes.len() {
        let before = order.len();
        for k in 0..nodes.len() {
            if !placed[k] && parent[k].is_none_or(|p| placed[usize::from(p)]) {
                placed[k] = true;
                order.push(k);
            }
        }
        if order.len() == before {
            return Err(format!("{at}: the node tree has a loop"));
        }
    }
    let mut at_place = vec![0u16; nodes.len()];
    for (place, &k) in order.iter().enumerate() {
        at_place[k] = u16::try_from(place).unwrap_or(u16::MAX);
    }
    let rig_nodes: Vec<RigNode> = order
        .iter()
        .map(|&k| {
            let n = &nodes[k];
            let (scale, rotation, translation) = local(n).to_scale_rotation_translation();
            RigNode {
                name: n
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                parent: parent[k].map(|p| at_place[usize::from(p)]),
                translation,
                rotation,
                scale,
            }
        })
        .collect();
    Ok((rig_nodes, at_place))
}

/// The document's animations of its nodes, each node by its place in [`tree`].
fn clips(
    doc: &Value,
    buffers: &[Vec<u8>],
    at_place: &[u16],
    at: &str,
) -> Result<Vec<Clip>, Refusal> {
    let read_accessor = |i: usize| accessor(doc, buffers, i).map_err(|e| format!("{at}: {e}"));
    let mut clips = Vec::new();
    for (k, a) in doc
        .get("animations")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
    {
        let samplers = a.get("samplers").and_then(Value::as_array);
        let mut channels = Vec::new();
        let mut duration = 0.0f32;
        for c in a
            .get("channels")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let target = c.get("target");
            let path = match target.and_then(|t| t.get("path")).and_then(Value::as_str) {
                Some("translation") => ChannelPath::Translation,
                Some("rotation") => ChannelPath::Rotation,
                Some("scale") => ChannelPath::Scale,
                // Morph weights move no joint.
                _ => continue,
            };
            let Some(node) = target
                .and_then(|t| index(t, "node"))
                .filter(|n| *n < at_place.len())
            else {
                continue;
            };
            let sampler = index(c, "sampler")
                .and_then(|s| samplers?.get(s))
                .ok_or_else(|| format!("{at}: animation {k} names a sampler it has not"))?;
            let interpolation = match sampler.get("interpolation").and_then(Value::as_str) {
                Some("STEP") => Interpolation::Step,
                Some("CUBICSPLINE") => Interpolation::CubicSpline,
                _ => Interpolation::Linear,
            };
            let (times, _) = read_accessor(
                index(sampler, "input").ok_or_else(|| format!("{at}: a sampler with no times"))?,
            )?;
            let (values, _) = read_accessor(
                index(sampler, "output")
                    .ok_or_else(|| format!("{at}: a sampler with no values"))?,
            )?;
            let width = if path == ChannelPath::Rotation { 4 } else { 3 };
            let per_key = if interpolation == Interpolation::CubicSpline {
                3
            } else {
                1
            };
            if values.width != width || values.count != times.count * per_key {
                return Err(format!(
                    "{at}: animation {k} has keys that do not match its times"
                ));
            }
            let values: Vec<Vec4> = values
                .values
                .chunks(width)
                .map(|v| Vec4::new(v[0], v[1], v[2], v.get(3).copied().unwrap_or(0.0)))
                .collect();
            duration = duration.max(times.values.last().copied().unwrap_or(0.0));
            channels.push(Channel {
                node: at_place[node],
                path,
                interpolation,
                times: times.values,
                values,
            });
        }
        let extra = |key: &str| {
            a.get("extras")
                .and_then(|e| e.get(key))
                .and_then(Value::as_f64)
                .map(|v| {
                    #[allow(clippy::cast_possible_truncation)] // a model's own number
                    let v = v as f32;
                    v
                })
                .filter(|v| v.is_finite() && *v > 0.0)
        };
        clips.push(Clip {
            name: a
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("animation {k}"), str::to_owned),
            duration,
            channels,
            stride: extra("stride"),
            hit: extra("hit"),
        });
    }
    Ok(clips)
}

/// Whether the glTF text `json` may have the states [`waking`] reads: few models do.
#[must_use]
pub fn may_wake(json: &[u8]) -> bool {
    json.windows(8).any(|w| w == b"\"waking\"")
}

/// The states of the model whose glTF text is `json`, at `at` in the pack: `None` for a model with
/// no animation named `waking` ([`crate::waking`]).
///
/// # Errors
/// A moving node with no name of its own, or animations [`decode_skin`] refuses.
pub fn waking(
    json: &[u8],
    at: &str,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Refusal>,
) -> Result<Option<crate::waking::Waking>, Refusal> {
    let (doc, buffers) = document(json, at, read)?;
    let named = |name: &str| {
        doc.get("animations")
            .and_then(Value::as_array)?
            .iter()
            .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
    };
    let Some(wakes) = named("waking") else {
        return Ok(None);
    };
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (rig, at_place) = tree(&nodes, at)?;
    let clips = clips(&doc, &buffers, &at_place, at)?;
    let mut glows = vec![false; rig.len()];
    for (k, n) in nodes.iter().enumerate() {
        glows[usize::from(at_place[k])] = n
            .get("extras")
            .and_then(|e| e.get("glows"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    let glow = wakes.get("extras").and_then(|e| floats::<2>(e, "glow"));
    crate::waking::Waking::new(rig, &glows, clips, glow)
        .map(Some)
        .map_err(|e| format!("{at}: {e}"))
}

/// The skinned body whose glTF text is `json`, at `at` in the pack: the first node with a mesh
/// and a skin, its primitives in bind space (glTF's axes), its skeleton and its animations.
///
/// # Errors
/// No skinned mesh, a primitive with no joints or weights, a joint past the skin's, or anything
/// [`decode`] refuses.
#[allow(clippy::too_many_lines)] // one pass over the skin, its mesh and its clips
pub fn decode_skin(
    json: &[u8],
    at: &str,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Refusal>,
) -> Result<crate::skin::SkinModel, Refusal> {
    use crate::skin::{Joint, Rig, SkinModel, SkinPrimitive};
    let (doc, buffers) = document(json, at, read)?;
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (rig_nodes, at_place) = tree(&nodes, at)?;
    let read_accessor = |i: usize| accessor(&doc, &buffers, i).map_err(|e| format!("{at}: {e}"));
    let (mesh, skin) = nodes
        .iter()
        .find_map(|n| Some((index(n, "mesh")?, index(n, "skin")?)))
        .ok_or_else(|| format!("{at}: no node with a mesh and a skin"))?;
    let skin_v = doc
        .get("skins")
        .and_then(|s| s.get(skin))
        .ok_or_else(|| format!("{at}: no skin {skin}"))?;
    let joint_nodes: Vec<usize> = skin_v
        .get("joints")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|j| j.as_u64().and_then(|j| usize::try_from(j).ok()))
                .collect()
        })
        .unwrap_or_default();
    if joint_nodes.is_empty() || joint_nodes.iter().any(|&j| j >= nodes.len()) {
        return Err(format!(
            "{at}: the skin names no joints, or a node there is none of"
        ));
    }
    let inverse_binds: Vec<Mat4> = match index(skin_v, "inverseBindMatrices") {
        Some(i) => {
            let (a, _) = read_accessor(i)?;
            if a.width != 16 || a.count != joint_nodes.len() {
                return Err(format!(
                    "{at}: inverse bind matrices that do not match the joints"
                ));
            }
            a.values
                .as_chunks::<16>()
                .0
                .iter()
                .map(Mat4::from_cols_array)
                .collect()
        }
        None => vec![Mat4::IDENTITY; joint_nodes.len()],
    };
    let part_of = |n: &Value| -> Option<u16> {
        if let Some(p) = n
            .get("extras")
            .and_then(|e| e.get("part"))
            .and_then(Value::as_u64)
        {
            return u16::try_from(p).ok();
        }
        let name = n.get("name").and_then(Value::as_str)?;
        let digits = name.strip_prefix("part_")?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    let joints: Vec<Joint> = joint_nodes
        .iter()
        .zip(&inverse_binds)
        .map(|(&n, &ib)| Joint {
            node: at_place[n],
            inverse_bind: ib,
            part: part_of(&nodes[n]),
        })
        .collect();
    let primitives_v = doc
        .get("meshes")
        .and_then(|m| m.get(mesh))
        .and_then(|m| m.get("primitives"))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{at}: no mesh {mesh}"))?;
    let mut primitives = Vec::with_capacity(primitives_v.len());
    for p in primitives_v {
        if index(p, "mode").unwrap_or(4) != 4 {
            return Err(format!(
                "{at}: a primitive that is not triangles is not read"
            ));
        }
        let attrs = p
            .get("attributes")
            .ok_or_else(|| format!("{at}: a primitive with no attributes"))?;
        let attr = |name: &str| index(attrs, name).map(read_accessor).transpose();
        let (pos, _) = attr("POSITION")?.ok_or_else(|| format!("{at}: no positions"))?;
        let count = pos.count;
        if pos.width != 3 {
            return Err(format!("{at}: positions are not three numbers"));
        }
        let positions: Vec<Vec3> = pos
            .values
            .as_chunks::<3>()
            .0
            .iter()
            .map(|v| Vec3::from_array(*v))
            .collect();
        let indices: Vec<u32> = match index(p, "indices") {
            Some(i) => read_accessor(i)?
                .1
                .ok_or_else(|| format!("{at}: indices that are not unsigned integers"))?,
            None => (0..u32::try_from(count).unwrap_or(u32::MAX)).collect(),
        };
        if !indices.len().is_multiple_of(3) || indices.iter().any(|i| *i as usize >= count) {
            return Err(format!("{at}: indices that do not make whole triangles"));
        }
        let normals: Vec<Vec3> = match attr("NORMAL")? {
            Some((a, _)) if a.width == 3 && a.count == count => a
                .values
                .as_chunks::<3>()
                .0
                .iter()
                .map(|v| Vec3::from_array(*v).normalize_or_zero())
                .collect(),
            Some(_) => return Err(format!("{at}: normals that do not match the positions")),
            None => {
                let mut n = vec![Vec3::Y; count];
                for t in indices.as_chunks::<3>().0 {
                    let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
                    let f = (positions[b] - positions[a])
                        .cross(positions[c] - positions[a])
                        .normalize_or_zero();
                    for v in [a, b, c] {
                        n[v] = f;
                    }
                }
                n
            }
        };
        let uvs: Vec<[f32; 2]> = match attr("TEXCOORD_0")? {
            Some((a, _)) if a.width == 2 && a.count == count => {
                a.values.as_chunks::<2>().0.to_vec()
            }
            Some(_) => return Err(format!("{at}: texture coordinates that do not match")),
            None => vec![[0.0; 2]; count],
        };
        let joint_ids: Vec<[u16; 4]> = match attr("JOINTS_0")? {
            Some((a, Some(ints))) if a.width == 4 && a.count == count => ints
                .as_chunks::<4>()
                .0
                .iter()
                .map(|j| j.map(|x| u16::try_from(x).unwrap_or(u16::MAX)))
                .collect(),
            _ => return Err(format!("{at}: a primitive with no joints for its vertices")),
        };
        if joint_ids
            .iter()
            .flatten()
            .any(|&j| usize::from(j) >= joints.len())
        {
            return Err(format!("{at}: a vertex names a joint the skin has not"));
        }
        let weights: Vec<[f32; 4]> = match attr("WEIGHTS_0")? {
            Some((a, _)) if a.width == 4 && a.count == count => a
                .values
                .as_chunks::<4>()
                .0
                .iter()
                .map(|w| {
                    let sum: f32 = w.iter().map(|x| x.max(0.0)).sum();
                    if sum > 1e-6 {
                        w.map(|x| x.max(0.0) / sum)
                    } else {
                        [1.0, 0.0, 0.0, 0.0]
                    }
                })
                .collect(),
            _ => {
                return Err(format!(
                    "{at}: a primitive with no weights for its vertices"
                ))
            }
        };
        primitives.push(SkinPrimitive {
            positions,
            normals,
            uvs,
            joints: joint_ids,
            weights,
            indices,
            material: material(&doc, at, index(p, "material"))?,
        });
    }
    let clips = clips(&doc, &buffers, &at_place, at)?;
    Ok(SkinModel {
        rig: Rig {
            nodes: rig_nodes,
            joints,
        },
        primitives,
        clips,
    })
}

/// The id a pack names a model by, for messages.
#[must_use]
pub fn label(id: DataId) -> String {
    format!("{:#010X}", id.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One triangle, its height on glTF's second axis, with a cut-out material and a picture.
    fn one_triangle() -> (String, Vec<u8>) {
        let mut bin = Vec::new();
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
            for c in p {
                bin.extend(c.to_le_bytes());
            }
        }
        for uv in [[0.0f32, 1.0], [1.0, 1.0], [0.0, 0.0]] {
            for c in uv {
                bin.extend(c.to_le_bytes());
            }
        }
        for i in [0u16, 1, 2] {
            bin.extend(i.to_le_bytes());
        }
        bin.extend([0, 0]);
        let json = r#"{
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "translation": [0, 0, 5]}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1},
                "indices": 2, "material": 0}]}],
            "materials": [{"alphaMode": "MASK", "doubleSided": true,
                "pbrMetallicRoughness": {"baseColorTexture": {"index": 0},
                    "metallicFactor": 0, "roughnessFactor": 0.75}}],
            "textures": [{"source": 0}],
            "images": [{"uri": "../shared/needle%20card.png"}],
            "buffers": [{"uri": "tri.bin", "byteLength": 62}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 24},
                {"buffer": 0, "byteOffset": 60, "byteLength": 6}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR"}
            ]
        }"#;
        (json.to_owned(), bin)
    }

    /// An accessor whose count is too large to count its bytes is refused, not overflowed.
    #[test]
    fn an_accessor_too_large_to_count_is_refused() {
        let (json, bin) = one_triangle();
        let json = json.replacen(
            r#""count": 3, "type": "VEC3""#,
            r#""count": 1537228672809129302, "type": "VEC3""#,
            1,
        );
        let r = std::panic::catch_unwind(|| {
            decode(json.as_bytes(), "tree/lod0.gltf", &mut |_| Ok(bin.clone())).is_err()
        });
        assert_eq!(r.ok(), Some(true));
    }

    /// A node graph that names the same children over and over is refused in good time, not
    /// walked once a path: forty levels of two children each would be a trillion visits.
    #[test]
    fn a_node_graph_that_multiplies_is_refused() {
        let (json, bin) = one_triangle();
        let nodes: Vec<String> = (0..40)
            .map(|i| format!(r#"{{"children": [{0}, {0}]}}"#, i + 1))
            .chain(std::iter::once(r#"{"mesh": 0}"#.to_owned()))
            .collect();
        let json = json.replacen(
            r#""nodes": [{"mesh": 0, "translation": [0, 0, 5]}]"#,
            &format!(r#""nodes": [{}]"#, nodes.join(",")),
            1,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx
                .send(decode(json.as_bytes(), "tree/lod0.gltf", &mut |_| Ok(bin.clone())).is_err());
        });
        let refused = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(refused, Ok(true), "the walk did not end within 10 s");
    }

    #[test]
    fn a_model_is_read_upright_with_its_material_and_its_pictures_beside_it() {
        let (json, bin) = one_triangle();
        let mut asked = Vec::new();
        let prims = decode(json.as_bytes(), "tree/lod0.gltf", &mut |path| {
            asked.push(path.to_owned());
            Ok(bin.clone())
        })
        .expect("the triangle reads");
        assert_eq!(asked, ["tree/tri.bin"]);
        assert_eq!(prims.len(), 1);
        let p = &prims[0];
        assert_eq!(p.indices, [0, 1, 2]);
        let at = |v: usize| {
            let f = &p.vertices[v * VERTEX_FLOATS..(v + 1) * VERTEX_FLOATS];
            Vec3::new(f[0], f[1], f[2])
        };
        // glTF's second axis is the height; the node's push along its third is a step south.
        assert!(at(0).distance(Vec3::new(0.0, -5.0, 0.0)) < 1e-6);
        assert!(at(1).distance(Vec3::new(1.0, -5.0, 0.0)) < 1e-6);
        assert!(at(2).distance(Vec3::new(0.0, -5.0, 2.0)) < 1e-6);
        // No normals given: the triangle's own, facing south here, toward glTF's front.
        let n = Vec3::new(p.vertices[3], p.vertices[4], p.vertices[5]);
        assert!(n.distance(Vec3::new(0.0, -1.0, 0.0)) < 1e-6, "{n}");
        // The tangent runs the way the first texture coordinate grows: east.
        let t = Vec3::new(p.vertices[6], p.vertices[7], p.vertices[8]);
        assert!(t.distance(Vec3::X) < 1e-6, "{t}");
        assert_eq!(
            p.vertices[12..16],
            [1.0; 4],
            "white where no colour is given"
        );
        assert_eq!(p.material.alpha_cutoff, Some(0.5));
        assert!(p.material.double_sided);
        assert_eq!(p.material.metallic, 0.0);
        assert_eq!(p.material.roughness, 0.75);
        assert_eq!(
            p.material.base_color_image.as_deref(),
            Some("shared/needle card.png")
        );
    }

    #[test]
    fn a_model_the_reader_cannot_draw_whole_is_refused() {
        let (json, bin) = one_triangle();
        let refused = |from: &str, to: &str| {
            assert!(json.contains(from), "{from}");
            decode(json.replacen(from, to, 1).as_bytes(), "m.gltf", &mut |_| {
                Ok(bin.clone())
            })
            .is_err()
        };
        assert!(refused("\"2.0\"", "\"1.0\""));
        assert!(refused("\"indices\": 2,", "\"indices\": 2, \"mode\": 1,"));
        assert!(refused("\"byteLength\": 62", "\"byteLength\": 99"));
        assert!(refused(
            "\"count\": 3, \"type\": \"VEC3\"",
            "\"count\": 4, \"type\": \"VEC3\""
        ));
        assert!(refused("{\"index\": 0}", "{\"index\": 0, \"texCoord\": 1}"));
        assert!(refused(
            "\"tri.bin\"",
            "\"data:application/octet-stream;base64,AAAA\""
        ));
        assert!(decode(b"glTF\x02\0\0\0", "m.glb", &mut |_| Ok(Vec::new())).is_err());
        assert!(decode(json.as_bytes(), "m.gltf", &mut |_| Err("missing".into())).is_err());
    }

    /// A material's extras may draw its primitive with the setup's own retail surface, made of
    /// what they say; a material without them draws its own pictures.
    /// A material glows by the largest part of its `emissiveFactor`, held to 1, and not without one.
    #[test]
    fn a_material_glows_by_its_emissive_factor() {
        let doc = serde_json::json!({"materials": [
            {"emissiveFactor": [1.0, 0.2, 0.1]},
            {"emissiveFactor": [0.0, 3.0, 0.0]},
            {}
        ]});
        let glow = |i| material(&doc, "m.gltf", Some(i)).expect("reads").emissive;
        assert_eq!((glow(0), glow(1), glow(2)), (1.0, 1.0, 0.0));
    }

    /// An `emissiveTexture` names where a material glows, by its `emissiveFactor`, or fully where it
    /// names none.
    #[test]
    fn an_emissive_texture_names_where_a_material_glows() {
        let doc = serde_json::json!({
            "images": [{"uri": "glow.png"}],
            "textures": [{"source": 0}],
            "materials": [
                {"emissiveTexture": {"index": 0}, "emissiveFactor": [0.5, 0.2, 0.0]},
                {"emissiveTexture": {"index": 0}},
                {"emissiveFactor": [0.4, 0.0, 0.0]}
            ]
        });
        let glow = |i| {
            let m = material(&doc, "chest/m.gltf", Some(i)).expect("reads");
            (m.emissive_image, m.emissive)
        };
        let map = Some("chest/glow.png".to_owned());
        assert_eq!(glow(0), (map.clone(), 0.5));
        assert_eq!(glow(1), (map, 1.0));
        assert_eq!(glow(2), (None, 0.4));
    }

    /// A material's `extras.brew` makes it a liquid that moves, its swirl, boil and rainbow held
    /// to their ranges; a rainbow under a second turns not at all.
    #[test]
    fn a_brew_swirls_boils_and_turns_through_the_rainbow() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"brew": {"swirl": 1.0, "boil": 0.7, "rainbow": 30.0}}},
            {"extras": {"brew": {"swirl": 9.0, "boil": 3.0, "rainbow": 0.5}}},
            {"extras": {"gloss": 0.5}}
        ]});
        let brew = |i| material(&doc, "m.gltf", Some(i)).expect("reads").brew;
        assert_eq!(
            brew(0),
            Some(Brew {
                swirl: 1.0,
                boil: 0.7,
                rainbow: 30.0
            })
        );
        assert_eq!(
            brew(1),
            Some(Brew {
                swirl: 4.0,
                boil: 1.0,
                rainbow: 0.0
            })
        );
        assert_eq!(brew(2), None);
    }

    /// A material's `extras.blink` makes its glow blink, its phase wrapped into one blink and its lit
    /// share held to its range; a blink under a tenth of a second blinks not at all.
    #[test]
    fn a_blink_wraps_its_phase_and_holds_its_lit_share() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"blink": {"period": 0.9, "phase": 1.25, "on": 0.5}}},
            {"extras": {"blink": {"period": 120.0, "on": 1.0}}},
            {"extras": {"blink": {"period": 0.05}}},
            {"extras": {"gloss": 0.5}}
        ]});
        let blink = |i| material(&doc, "m.gltf", Some(i)).expect("reads").blink;
        assert_eq!(
            blink(0),
            Some(Blink {
                period: 0.9,
                phase: 0.25,
                on: 0.5
            })
        );
        assert_eq!(
            blink(1),
            Some(Blink {
                period: 60.0,
                phase: 0.0,
                on: 0.95
            })
        );
        assert_eq!((blink(2), blink(3)), (None, None));
    }

    /// A material's `extras.scroll` runs its picture on, held to four repeats a second; a still
    /// scroll or one that does not read runs not at all.
    #[test]
    fn a_scroll_runs_its_picture_on_held_to_its_range() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"scroll": [0.0, -0.15]}},
            {"extras": {"scroll": [9.0, -0.5]}},
            {"extras": {"scroll": [0.0, 0.0]}},
            {"extras": {"scroll": [0.5]}},
            {"extras": {"gloss": 0.5}}
        ]});
        let scroll = |i| material(&doc, "m.gltf", Some(i)).expect("reads").scroll;
        assert_eq!(scroll(0), Some([0.0, -0.15]));
        assert_eq!(scroll(1), Some([4.0, -0.5]));
        assert_eq!((scroll(2), scroll(3), scroll(4)), (None, None, None));
    }

    /// A material's `extras.pool` makes it still water; any other material is not.
    /// A document's `extras.fountain` gives its spouts and its basins' water in the world's axes;
    /// rows that do not read are left out, and a document with none has no fountain.
    #[test]
    fn a_document_may_name_its_fountains_spouts_and_water() {
        let json = br#"{"extras": {"fountain": {
            "spouts": [[0.1, 1.3, -0.9, 0.0, 0.2, -0.5], [1, 2]],
            "pools": [[-1.0, -1.0, 1.0, 1.0, 0.6]],
            "tint": [0.2, 0.9, 1.4]
        }}}"#;
        let f = fountain(json).expect("a fountain");
        assert_eq!(f.tint, Some(Vec3::new(0.2, 0.9, 1.0)));
        assert_eq!(
            f.spouts,
            vec![(Vec3::new(0.1, 0.9, 1.3), Vec3::new(0.0, 0.5, 0.2))]
        );
        assert_eq!(
            f.pools,
            vec![(Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0), 0.6)]
        );
        assert_eq!(fountain(br#"{"extras": {}}"#), None);
    }

    #[test]
    fn a_material_may_be_still_water() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"pool": true}},
            {"extras": {"pool": false}},
            {}
        ]});
        let pool = |i| material(&doc, "m.gltf", Some(i)).expect("reads").pool;
        assert_eq!((pool(0), pool(1), pool(2)), (true, false, false));
    }

    /// A material's `extras.coverage` lays it over a surface by its vertices' alpha, and its
    /// `extras.height` names its height picture as a texture reference does.
    #[test]
    fn a_material_may_be_an_overlay_with_a_height_picture() {
        let doc = serde_json::json!({
            "materials": [{"extras": {"coverage": true, "height": {"index": 0}}}, {}],
            "textures": [{"source": 0}],
            "images": [{"uri": "moss_height.png"}]
        });
        let overlay = material(&doc, "cells/m.gltf", Some(0)).expect("reads");
        assert!(overlay.coverage);
        assert!(overlay
            .height_image
            .is_some_and(|p| p.ends_with("moss_height.png")));
        let plain = material(&doc, "cells/m.gltf", Some(1)).expect("reads");
        assert!(!plain.coverage && plain.height_image.is_none());
    }

    #[test]
    fn a_mirror_material_is_smooth_unless_it_names_its_roughness() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"mirror": "tinted"}},
            {"pbrMetallicRoughness": {"roughnessFactor": 0.4}, "extras": {"mirror": "plain"}},
            {},
            {"extras": {"mirror": "gold"}}
        ]});
        let gold = material(&doc, "m.gltf", Some(0)).expect("reads");
        assert_eq!(gold.mirror, Some(Mirror::Tinted));
        assert!((gold.roughness - pyreal_assets::art_pack::MIRROR_ROUGHNESS).abs() < 1e-6);
        let brushed = material(&doc, "m.gltf", Some(1)).expect("reads");
        assert_eq!(brushed.mirror, Some(Mirror::Plain));
        assert!((brushed.roughness - 0.4).abs() < 1e-6);
        let plain = material(&doc, "m.gltf", Some(2)).expect("reads");
        assert_eq!((plain.mirror, plain.roughness), (None, 1.0));
        assert!(material(&doc, "m.gltf", Some(3)).is_err());
    }

    #[test]
    fn a_material_may_be_a_pane_onto_a_room() {
        let doc = serde_json::json!({
        "images": [{"uri": "flat.png"}, {"uri": "hall.png"}],
        "textures": [{"source": 0}, {"source": 1}],
        "materials": [
            {"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
             "extras": {"vista": {"pane": [-0.5, 0, 1, 2], "tiles": [{"size": [1, 1]}],
                "room": {"width": 3, "depth": 6, "ceiling": 3}, "picture": {"index": 1}}}},
            {"extras": {"vista": {"pane": [-0.5, 0, 1, 2]}}}
        ]});
        let pane = material(&doc, "m/m.gltf", Some(0)).expect("reads");
        // Its own picture stays the flat one, for what draws no vista.
        assert!(pane.base_color_image.is_some_and(|p| p.contains("flat")));
        let v = pane.vista.expect("a vista");
        assert!(v.picture.is_some_and(|p| p.contains("hall")));
        assert_eq!((v.normal, v.room.room.depth), (None, 6.0));
        assert!(material(&doc, "m/m.gltf", Some(1)).is_err(), "no room");
    }

    #[test]
    fn a_material_may_name_any_retail_surface_by_its_id() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"retail_surface_id": "0x080003F9"}},
            {"extras": {"retail_surface_id": "0x05002737"}}
        ]});
        let hive = material(&doc, "m.gltf", Some(0))
            .expect("reads")
            .retail
            .expect("retail");
        assert_eq!(hive.id, Some(0x0800_03F9));
        assert_eq!(
            material(&doc, "m.gltf", Some(1)).expect("reads").retail,
            None,
            "a picture is no surface"
        );
    }

    #[test]
    fn a_material_may_be_drawn_with_the_setups_retail_surface() {
        let doc = serde_json::json!({"materials": [
            {"extras": {"retail_surface": 1, "retail_part": 2, "clear": 0.5, "refraction": 1.34,
                        "gloss": 0.85, "glow": 0.15, "sparkle": 0.6}},
            {"extras": {"retail_surface": 0, "solid": true, "clear": 7}},
            {"extras": {"gloss": 0.5}}
        ]});
        let gel = material(&doc, "m.gltf", Some(0))
            .expect("reads")
            .retail
            .expect("retail");
        assert_eq!((gel.part, gel.surface), (2, 1));
        assert_eq!(gel.matter.clear, Some(0.5));
        assert_eq!(gel.matter.gloss, Some(0.85));
        assert!((gel.matter.refraction - 1.34).abs() < 1e-6 && !gel.matter.solid);
        assert!((gel.matter.sparkle - 0.6).abs() < 1e-6);
        assert_eq!(gel.matter.glow, Some(0.15));
        assert_eq!(gel.matter.sugar, 0.0);
        let core = material(&doc, "m.gltf", Some(1))
            .expect("reads")
            .retail
            .expect("retail");
        assert_eq!((core.part, core.surface), (0, 0));
        assert!(core.matter.solid);
        assert_eq!(core.matter.glow, None, "the surface's own luminosity kept");
        assert_eq!(core.matter.clear, Some(1.0), "a share at most one");
        assert_eq!(
            material(&doc, "m.gltf", Some(2)).expect("reads").retail,
            None
        );
    }

    #[test]
    fn a_path_beside_a_model_stays_inside_the_pack() {
        assert_eq!(beside("a/b/m.gltf", "t.png").as_deref(), Ok("a/b/t.png"));
        assert_eq!(beside("a/b/m.gltf", "../t.png").as_deref(), Ok("a/t.png"));
        assert_eq!(
            beside("m.gltf", "./x/t%2Dy.png").as_deref(),
            Ok("x/t-y.png")
        );
        assert!(beside("m.gltf", "../t.png").is_err());
        assert!(beside("a/m.gltf", "data:image/png;base64,AA").is_err());
    }
}
