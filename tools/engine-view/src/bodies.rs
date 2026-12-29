//! Creatures and characters placed for testing: a setup (with its own motion table or one named
//! beside it), or an Aluvian man or woman dressed as character creation dresses one, posed by the
//! engine's bodies mid-motion.

use std::sync::Arc;

use pyreal_animation::data::AnimAssets;
use pyreal_animation::parts::ObjDesc;
use pyreal_animation::MotionCommand;
use pyreal_dat::RetailDatStore;
use pyreal_engine::body::Body;
use pyreal_engine::waking::{State, WakingMeshes, Woken};
use pyreal_engine::world::AssetLoader;
use pyreal_engine::Engine;
use pyreal_primitives::{DataId, Frame};

/// What a body is made from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A setup, and the motion table it moves by when not its own.
    Setup(u32, Option<u32>),
    /// A character dressed by character creation.
    Character(Character),
}

/// A character's heritage, sex and the appearance choices that override creation's fixed roll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Character {
    pub heritage: u32,
    pub woman: bool,
    /// eyes, nose, mouth, hair, hair colour, eye colour, skin shade, hair shade, hat; then no hat.
    pub picks: [Option<f64>; 9],
    pub bare_head: bool,
}

/// The appearance keys [`Character::picks`] holds, in its order.
const PICKS: [&str; 9] = [
    "eyes",
    "nose",
    "mouth",
    "hair",
    "haircolor",
    "eyecolor",
    "skin",
    "hairshade",
    "cap",
];

/// One body to place: what it is and, block-local in the view's block, where (in front of the
/// camera when not given).
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    pub at: Option<(f32, f32, Option<f32>)>,
    /// The object's scale, as a creature's weenie gives it (1 its setup's own size).
    pub scale: f32,
    /// Its own pose and dress, in place of the command line's for every body.
    pub pose: Pose,
}

/// A body's own stance, motion, heading, time into the motion, walk, dress and worn items.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pose {
    pub stance: Option<MotionCommand>,
    pub motion: Option<MotionCommand>,
    pub facing: Option<f32>,
    /// Degrees it is tipped back about its own X axis before it is turned (a server's scenery).
    pub pitch: Option<f32>,
    pub time: Option<f64>,
    pub stride: Option<(f32, f32)>,
    /// Metres a second it climbs (falls when negative) beside its stride, facing along its flight
    /// as a projectile does: it keeps no height over the ground.
    pub fall: Option<f32>,
    /// Its weenie's script table, which its Launch and Explode scripts come from.
    pub table: Option<u32>,
    /// Its Launch script played when it is made, at this intensity (a spell projectile's).
    pub launch: Option<f32>,
    /// Seconds its default script runs before the first frame ([`SCRIPT_PREROLL`] when not given).
    pub preroll: Option<f64>,
    /// Swung round where it was put, its length pointing out (a weapon in a swing): the radius its
    /// foot keeps, metres, and degrees a second.
    pub swing: Option<(f32, f32)>,
    pub dress: Vec<Dress>,
    pub wear: Vec<Dress>,
    /// The object description the server sends for it, in place of a dress.
    pub look: pyreal_protocol::types::ObjDesc,
    /// Scripts played on it (a spell's cast) that far into the clip, seconds.
    pub scripts: Vec<(u32, f64)>,
    /// Metres over the ground, kept as it walks (a missile in flight).
    pub lift: Option<f32>,
    /// Its physics-description translucency, as its weenie gives it.
    pub translucency: Option<f32>,
    /// Its state word, as its weenie gives it: its lights go off without `LIGHTING_ON_PS`.
    pub state: Option<u32>,
    /// Faded as the close camera fades the player, every part.
    pub fade: Option<f32>,
    /// Walks at the height it was put at, not on the ground.
    pub keep_height: bool,
    /// When it comes into view, seconds into the clip, eased in as a server object is
    /// ([`pyreal_engine::appear`]).
    pub appear: Option<f64>,
    /// When the server deletes it, seconds into the clip: it stops and goes as a ghost.
    pub vanish: Option<f64>,
    /// When its impact comes, seconds into the clip: it stops, is hidden as a spell's impact
    /// hides it, and plays its Explode script.
    pub hit: Option<f64>,
    /// Its model held that share dissolved (0 to 1) for the whole clip, for timing the dissolve.
    pub dissolve: Option<f32>,
    /// Its weenie's class id, for the pack's bodies drawn for some weenies alone.
    pub wcid: u32,
    /// Its weenie is hidden from the interface (a lava or acid hotspot): never hovered or selected.
    pub hidden: bool,
    /// The server's id for it, which picks its look where the pack has several.
    pub id: Option<u32>,
    /// The placement its description names (103 for an item on a house hook), in place of resting.
    pub placement: Option<u32>,
    /// Held by an earlier body, by its place in the list, at that holding location of its setup
    /// (1 the right hand, 2 the left, 3 the shield's): it moves with the hand.
    pub held: Option<(usize, u32)>,
    /// How far its pack model has woken, where it is one that wakes; `--wake`'s when not given.
    pub wake: Option<Wake>,
    /// The camera is put at its eyes (`--eyes`).
    pub eyes: bool,
}

/// How far a pack model that wakes ([`pyreal_engine::waking`]) has woken: dull for good, that many
/// seconds after it was woken (before it when negative), or glowing already.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Wake {
    #[default]
    Dull,
    Since(f32),
    Glowing,
}

/// `dull`, `glowing`, or the seconds since it was woken.
pub fn wake(v: &str) -> Result<Wake, String> {
    match v.trim() {
        "dull" => Ok(Wake::Dull),
        "glowing" => Ok(Wake::Glowing),
        s => s
            .parse()
            .map(Wake::Since)
            .map_err(|_| format!("{s}: wake takes dull, SECONDS or glowing")),
    }
}

impl Wake {
    /// `self` asked for at the last of the frames drawn, `lead` seconds after the first.
    pub fn led(self, lead: f64) -> Self {
        match self {
            #[allow(clippy::cast_possible_truncation)]
            Self::Since(s) => Self::Since(s - lead as f32),
            w => w,
        }
    }

    /// The state of `model` woken so, `t` seconds on.
    fn state(self, model: &pyreal_engine::waking::Waking, t: f32) -> State {
        let since = match self {
            Self::Dull => return State::Dull,
            Self::Glowing => return State::Glowing(t),
            Self::Since(s) => s + t,
        };
        if since < 0.0 {
            State::Dull
        } else {
            model.step(State::Waking(0.0), since)
        }
    }
}

/// A body spec's `;KEY=VALUE` tail (`stance`, `motion`, `facing`, `pitch`, `time`, `stride`, `swing`, `dress`,
/// `wear`, `script=SCRIPT@SECONDS`, the last three repeated, `base=PALETTE`, `sub=PALETTE:OFFSET:LENGTH`
/// and `part=INDEX:MODEL` (a creature's own palette and part rows, the last two repeated), `lift`, `fall`, `table`, `launch`, `preroll`, `translucency`, `state`, `fade`,
/// `appear`, `vanish`, `hit`, `dissolve`, `id`, `placement`, `held=BODY:LOCATION`, `wcid`, `hidden`,
/// `wake`), split from the rest.
fn pose(spec: &str) -> Result<(&str, Pose), String> {
    let mut it = spec.split(';');
    let head = it.next().unwrap_or_default();
    let mut p = Pose::default();
    let n = |v: &str| v.trim().parse::<f32>().map_err(|e| format!("{v}: {e}"));
    for kv in it.map(str::trim).filter(|kv| !kv.is_empty()) {
        let (k, v) = kv
            .split_once('=')
            .ok_or(format!("{kv}: a body's own setting is KEY=VALUE"))?;
        match k.trim() {
            "stance" => p.stance = Some(command(v.trim())?),
            "motion" => p.motion = Some(command(v.trim())?),
            "facing" => p.facing = Some(n(v)?),
            "pitch" => p.pitch = Some(n(v)?),
            "time" => p.time = Some(f64::from(n(v)?)),
            "lift" => p.lift = Some(n(v)?),
            "fall" => p.fall = Some(n(v)?),
            "table" => p.table = Some(hex(v)?),
            "launch" => p.launch = Some(n(v)?),
            "preroll" => p.preroll = Some(f64::from(n(v)?)),
            "translucency" => p.translucency = Some(n(v)?),
            "state" => p.state = Some(hex(v)?),
            "fade" => p.fade = Some(n(v)?),
            "appear" => p.appear = Some(f64::from(n(v)?)),
            "vanish" => p.vanish = Some(f64::from(n(v)?)),
            "hit" => p.hit = Some(f64::from(n(v)?)),
            "dissolve" => p.dissolve = Some(n(v)?.clamp(0.0, 1.0)),
            "wcid" => p.wcid = v.trim().parse().map_err(|e| format!("{v}: {e}"))?,
            "hidden" => p.hidden = v.trim() == "1",
            "id" => p.id = Some(hex(v)?),
            "wake" => p.wake = Some(wake(v)?),
            "held" => {
                let (k, l) = v.split_once(':').ok_or("held takes BODY:LOCATION")?;
                let n = |v: &str| v.trim().parse::<u32>().map_err(|e| format!("{v}: {e}"));
                p.held = Some((n(k)? as usize, n(l)?));
            }
            "placement" => p.placement = Some(v.trim().parse().map_err(|e| format!("{v}: {e}"))?),
            "stride" => {
                let (x, y) = v.split_once(',').ok_or("stride takes VX,VY")?;
                p.stride = Some((n(x)?, n(y)?));
            }
            "swing" => {
                let (r, w) = v
                    .split_once(',')
                    .ok_or("swing takes RADIUS,DEG_PER_SECOND")?;
                p.swing = Some((n(r)?, n(w)?));
            }
            "dress" => p.dress.push(dress(v)?),
            "wear" => p.wear.push(dress(v)?),
            "base" => p.look.palette_id = hex(v)?,
            "sub" => p.look.subpalettes.push(sub_palette(v)?),
            "part" => p.look.anim_part_changes.push(part_change(v)?),
            "script" => {
                let (id, at) = v.split_once('@').ok_or("script takes SCRIPT@SECONDS")?;
                p.scripts.push((hex(id)?, f64::from(n(at)?)));
            }
            other => return Err(format!("{other}: not one of a body's own settings")),
        }
    }
    Ok((head, p))
}

/// `PALETTE:OFFSET:LENGTH`, the offset and length as the server's row and the wire hold them.
fn sub_palette(s: &str) -> Result<pyreal_protocol::types::Subpalette, String> {
    let byte = |v: &str| v.trim().parse::<u8>().map_err(|e| format!("{v}: {e}"));
    let [id, offset, length] = s.split(':').collect::<Vec<_>>()[..] else {
        return Err(format!("{s}: a sub-palette is PALETTE:OFFSET:LENGTH"));
    };
    Ok(pyreal_protocol::types::Subpalette {
        sub_id: hex(id)?,
        offset: byte(offset)?,
        num_colors: byte(length)?,
    })
}

/// `INDEX:MODEL`.
fn part_change(s: &str) -> Result<pyreal_protocol::types::AnimPartChange, String> {
    let (index, id) = s
        .split_once(':')
        .ok_or(format!("{s}: a part change is INDEX:MODEL"))?;
    Ok(pyreal_protocol::types::AnimPartChange {
        part_index: index.trim().parse().map_err(|e| format!("{index}: {e}"))?,
        part_id: hex(id)?,
    })
}

/// `look` written as the server writes it and read back as the client reads it off the wire.
fn described(look: &pyreal_protocol::types::ObjDesc) -> Result<ObjDesc, String> {
    use pyreal_protocol::archive::{Reader, Writer};
    let mut w = Writer::new();
    look.write(&mut w).map_err(|e| e.to_string())?;
    let bytes = w.into_inner();
    let read = pyreal_protocol::types::ObjDesc::read(&mut Reader::new(&bytes))
        .map_err(|e| e.to_string())?;
    println!("description: {} bytes, {read:02X?}", bytes.len());
    Ok(pyreal_client_runtime::movement::to_anim_objdesc(&read))
}

/// Prints each part's model, base palette and whether the description's colours reach it.
fn report_look(driver: &pyreal_animation::driver::MotionDriver) {
    for (i, p) in driver.part_array.parts.iter().enumerate() {
        let shifted = p
            .surface_overrides
            .as_ref()
            .is_some_and(|s| s.shift_palette.is_some());
        println!(
            "part {i}: {} base palette {}{}",
            p.gfxobj_id,
            p.original_palette_id,
            if shifted { ", recoloured" } else { "" }
        );
    }
}

fn hex(s: &str) -> Result<u32, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(t, 16).map_err(|e| format!("{s}: {e}"))
}

fn place(s: &str) -> Result<Option<(f32, f32, Option<f32>)>, String> {
    let n = |v: &str| v.trim().parse::<f32>().map_err(|e| format!("{v}: {e}"));
    let p: Vec<&str> = s.split(',').collect();
    match p.as_slice() {
        [x, y] => Ok(Some((n(x)?, n(y)?, None))),
        [x, y, z] => Ok(Some((n(x)?, n(y)?, Some(n(z)?)))),
        _ => Err(format!("{s}: a place is X,Y or X,Y,Z")),
    }
}

/// `SETUP[/MOTION_TABLE][*SCALE][@X,Y[,Z]][;KEY=VALUE]...`.
pub fn object(spec: &str) -> Result<Spec, String> {
    let (spec, pose) = pose(spec)?;
    let (what, at) = spec
        .split_once('@')
        .map_or((spec, None), |(w, a)| (w, Some(a)));
    let (what, scale) = what
        .split_once('*')
        .map_or((what, None), |(w, s)| (w, Some(s)));
    let (setup, table) = what
        .split_once('/')
        .map_or((what, None), |(s, t)| (s, Some(t)));
    let scale = match scale {
        Some(s) => s
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|s| s.is_finite() && *s > 0.0)
            .ok_or(format!("{s}: a scale is a number over 0"))?,
        None => 1.0,
    };
    Ok(Spec {
        kind: Kind::Setup(hex(setup)?, table.map(hex).transpose()?),
        at: at.map(place).transpose()?.flatten(),
        scale,
        pose,
    })
}

/// `male|female[@X,Y[,Z]][;KEY=VALUE]...`.
pub fn character(spec: &str) -> Result<Spec, String> {
    let (spec, pose) = pose(spec)?;
    let (what, at) = spec
        .split_once('@')
        .map_or((spec, None), |(w, a)| (w, Some(a)));
    let mut it = what.split(',');
    let who = it.next().unwrap_or_default().trim();
    let (heritage, sex) = who
        .split_once('-')
        .map_or((1, who), |(h, s)| (h.parse().unwrap_or(1), s));
    let woman = match sex {
        "male" | "man" => false,
        "female" | "woman" => true,
        other => {
            return Err(format!(
                "--character takes [HERITAGE-]male|female, not {other}"
            ))
        }
    };
    let mut c = Character {
        heritage,
        woman,
        picks: [None; 9],
        bare_head: false,
    };
    for kv in it {
        if kv.trim() == "bare" {
            c.bare_head = true;
            continue;
        }
        let (k, v) = kv
            .split_once('=')
            .ok_or(format!("{kv}: a choice is KEY=VALUE"))?;
        let i = PICKS
            .iter()
            .position(|p| *p == k.trim())
            .ok_or(format!("{k}: one of {PICKS:?}"))?;
        c.picks[i] = Some(v.trim().parse().map_err(|_| format!("{kv}: a number"))?);
    }
    Ok(Spec {
        kind: Kind::Character(c),
        at: at.map(place).transpose()?.flatten(),
        scale: 1.0,
        pose,
    })
}

/// A setup dressed as the server dresses a creature: clothing base, palette template, shade and
/// base palette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dress {
    pub clothing: u32,
    pub template: u32,
    pub shade: f64,
    pub palette: u32,
}

/// `CLOTHING,TEMPLATE,SHADE[,PALETTE]`.
pub fn dress(spec: &str) -> Result<Dress, String> {
    let p: Vec<&str> = spec.split(',').collect();
    let (clothing, template, shade, palette) = match p.as_slice() {
        [c, t, s, p] => (c, t, s, *p),
        [c, t, s] => (c, t, s, "0"),
        _ => {
            return Err(format!(
                "{spec}: a dress is CLOTHING,TEMPLATE,SHADE[,PALETTE]"
            ))
        }
    };
    Ok(Dress {
        clothing: hex(clothing)?,
        template: template
            .trim()
            .parse()
            .map_err(|e| format!("{template}: {e}"))?,
        shade: shade.trim().parse().map_err(|e| format!("{shade}: {e}"))?,
        palette: hex(palette)?,
    })
}

/// A motion command by its name (`WalkForward`, `HandCombat`, …).
pub fn command(name: &str) -> Result<MotionCommand, String> {
    MotionCommand::from_name(name).ok_or(format!("no motion command named {name}"))
}

/// An Aluvian man or woman as character creation dresses one from a fixed roll of its random
/// draws: the setup, its object description, its sex's motion table and its sex's scale.
fn dressed(store: &RetailDatStore, who: Character) -> Option<(DataId, ObjDesc, DataId, f32)> {
    let woman = who.woman;
    use pyreal_assets::Decode;
    let tables = pyreal_chargen::CreationTables::read(store)?;
    let cg = &tables.chargen;
    let mut state = pyreal_chargen::CharGenState::default();
    state.clothing = std::rc::Rc::clone(&tables.clothing);
    let seed = if woman { 9 } else { 5 };
    state.rng = pyreal_chargen::CharGenRng::new(seed, seed.unsigned_abs());
    state.reset(cg, &tables.skills);
    state.set_heritage_group(cg, &tables.skills, who.heritage);
    state.set_gender(cg, if woman { 2 } else { 1 });
    state.randomize_appearance(cg, false);
    state.randomize_clothing(cg, false);
    let int = pyreal_primitives::num::to_i32_f64;
    let p = who.picks;
    for (field, v) in [
        (&mut state.eyes_strip, p[0]),
        (&mut state.nose_strip, p[1]),
        (&mut state.mouth_strip, p[2]),
        (&mut state.hair_style, p[3]),
        (&mut state.hair_color, p[4]),
        (&mut state.eye_color, p[5]),
    ] {
        if let Some(v) = v {
            *field = int(v);
        }
    }
    if let Some(v) = p[6] {
        state.skin_shade = v;
    }
    if let Some(v) = p[7] {
        state.hair_shade = v;
    }
    if let Some(v) = p[8] {
        state.headgear_style = int(v);
    }
    if who.bare_head {
        state.headgear_style = -1;
    }
    println!(
        "character {}-{}: eyes {} nose {} mouth {} hair {} colour {} eyes colour {} skin {:.3} hair shade {:.3}",
        who.heritage, if woman { "female" } else { "male" }, state.eyes_strip, state.nose_strip,
        state.mouth_strip, state.hair_style, state.hair_color, state.eye_color, state.skin_shade, state.hair_shade
    );
    let setup = state.get_setup_id(cg);
    let table = state.sex(cg).map_or(DataId(0), |s| s.motion_table);
    #[allow(clippy::cast_precision_loss)] // a percentage
    let scale = state
        .sex(cg)
        .filter(|s| s.scale > 0)
        .map_or(1.0, |s| s.scale as f32 / 100.0);
    let mut palettes = |id: DataId| -> Vec<DataId> {
        let read = || -> Option<Vec<DataId>> {
            let bytes = pyreal_primitives::AssetSource::read(store, id).ok()?;
            Some(
                pyreal_assets::material::PaletteSet::decode_payload_in(
                    store.era_of(id),
                    id,
                    &bytes,
                )
                .ok()?
                .palette_ids,
            )
        };
        read().unwrap_or_default()
    };
    let (od, _) =
        pyreal_chargen::dress::chargen_objdesc(cg, &state, &tables.clothing, setup, &mut palettes);
    Some((setup, od, table, scale))
}

/// Setup `setup`'s object description in `dress`, each layer over the last as the server dresses a
/// creature in what it wears; the first layer's palette is the base palette.
fn dressed_setup(store: &RetailDatStore, setup: DataId, dress: &[Dress]) -> Option<ObjDesc> {
    let mut od = ObjDesc {
        palette_id: DataId(dress.first()?.palette),
        ..ObjDesc::default()
    };
    for d in dress {
        if !dress_layer(store, setup, *d, &mut od) {
            println!("{:#010X}: the dress will not build", d.clothing);
            return None;
        }
    }
    let parts: Vec<String> = od
        .part_changes
        .iter()
        .map(|c| format!("{}={}", c.part_index, c.part_id))
        .collect();
    println!(
        "dress: parts [{}], {} texture changes, {} subpalettes",
        parts.join(" "),
        od.texture_changes.len(),
        od.subpalettes.len()
    );
    Some(od)
}

/// Lays worn item `d` over `od` as the server dresses a creature in it; the parts it covers.
fn wear(store: &RetailDatStore, setup: DataId, d: Dress, od: &mut ObjDesc) -> Vec<u32> {
    use pyreal_assets::Decode;
    let id = DataId(d.clothing);
    let Some(table) = pyreal_primitives::AssetSource::read(store, id)
        .ok()
        .and_then(|b| {
            pyreal_assets::ClothingTable::decode_payload_in(store.era_of(id), id, &b).ok()
        })
    else {
        return Vec::new();
    };
    let Some(base) = table.clothing_bases.get(&setup) else {
        return Vec::new();
    };
    let covered = base.iter().map(|e| e.part_num).collect();
    // A template the table lacks is its first, as the server takes it.
    let template = if table.palette_templates.contains_key(&d.template) {
        d.template
    } else {
        table.palette_templates.keys().next().copied().unwrap_or(0)
    };
    let mut palettes = |id: DataId| -> Vec<DataId> {
        pyreal_primitives::AssetSource::read(store, id)
            .ok()
            .and_then(|b| {
                pyreal_assets::material::PaletteSet::decode_payload_in(store.era_of(id), id, &b)
                    .ok()
            })
            .map(|s| s.palette_ids)
            .unwrap_or_default()
    };
    pyreal_chargen::dress::build_obj_desc(&table, setup, template, d.shade, &mut palettes, od);
    covered
}

/// Setup `setup` in the items `worn`, as the server dresses a creature in its equipment: each item
/// over the last, the parts none covers its own (`own`, all but the head); with none covered, `dress`.
fn worn_setup(
    store: &RetailDatStore,
    setup: DataId,
    own: &[DataId],
    dress: &[Dress],
    worn: &[Dress],
) -> Option<ObjDesc> {
    let mut od = ObjDesc {
        palette_id: DataId(dress.first().or(worn.first())?.palette),
        ..ObjDesc::default()
    };
    let mut covered = Vec::new();
    for d in worn {
        covered.extend(wear(store, setup, *d, &mut od));
    }
    if covered.is_empty() {
        return if dress.is_empty() {
            Some(od)
        } else {
            dressed_setup(store, setup, dress)
        };
    }
    for (k, part) in (0u32..).zip(own) {
        if !covered.contains(&k) && k != 0x10 {
            od.part_changes
                .push(pyreal_animation::parts::AnimPartChange {
                    part_index: k,
                    part_id: *part,
                });
        }
    }
    println!(
        "worn: {} part changes, {} texture changes, {} subpalettes",
        od.part_changes.len(),
        od.texture_changes.len(),
        od.subpalettes.len()
    );
    Some(od)
}

/// Lays clothing `d` over `od`; with no entry for the setup only its palette template, as the
/// server dresses one.
fn dress_layer(store: &RetailDatStore, setup: DataId, d: Dress, od: &mut ObjDesc) -> bool {
    use pyreal_assets::Decode;
    let id = DataId(d.clothing);
    let Some(mut table) = pyreal_primitives::AssetSource::read(store, id)
        .ok()
        .and_then(|b| {
            pyreal_assets::ClothingTable::decode_payload_in(store.era_of(id), id, &b).ok()
        })
    else {
        return false;
    };
    table.clothing_bases.entry(setup).or_default();
    let mut palettes = |id: DataId| -> Vec<DataId> {
        let read = || -> Option<Vec<DataId>> {
            let bytes = pyreal_primitives::AssetSource::read(store, id).ok()?;
            Some(
                pyreal_assets::material::PaletteSet::decode_payload_in(
                    store.era_of(id),
                    id,
                    &bytes,
                )
                .ok()?
                .palette_ids,
            )
        };
        read().unwrap_or_default()
    };
    pyreal_chargen::dress::build_obj_desc(&table, setup, d.template, d.shade, &mut palettes, od)
}

/// Makes the body `spec` names, standing at `frame` (render space), in `style` doing `motion`.
pub fn make(
    store: &Arc<RetailDatStore>,
    spec: &Spec,
    frame: Frame,
    style: Option<MotionCommand>,
    motion: Option<MotionCommand>,
    dress: &[Dress],
    worn: &[Dress],
) -> Result<Body, String> {
    let assets: Arc<dyn AnimAssets> = Arc::new(pyreal_world_data::anim_assets::DatAnimAssets::new(
        Arc::clone(store),
    ));
    let (setup, od, table, scale) = match spec.kind {
        Kind::Setup(s, t) => {
            let look = &spec.pose.look;
            let od = if *look != pyreal_protocol::types::ObjDesc::default() {
                Some(described(look)?)
            } else if !worn.is_empty() {
                let own = assets
                    .setup(DataId(s))
                    .map(|d| d.parts.clone())
                    .unwrap_or_default();
                Some(
                    worn_setup(store, DataId(s), &own, dress, worn)
                        .ok_or("the dress will not build")?,
                )
            } else if dress.is_empty() {
                None
            } else {
                Some(dressed_setup(store, DataId(s), dress).ok_or("the dress will not build")?)
            };
            (DataId(s), od, t.map(DataId), spec.scale)
        }
        Kind::Character(who) => {
            let (s, mut od, t, scale) =
                dressed(store, who).ok_or("the creation tables will not read")?;
            // What it wears goes over its creation dress, its face kept.
            for d in worn {
                wear(store, s, *d, &mut od);
            }
            (s, Some(od), Some(t), scale)
        }
    };
    let scripted = assets
        .setup(setup)
        .is_some_and(|d| d.default_script.is_some());
    let mut body = Body::new(Arc::clone(&assets), setup, od.as_ref(), frame).ok_or(format!(
        "{setup}: the setup or one of its parts will not load"
    ))?;
    body.wcid = spec.pose.wcid;
    if spec.pose.look != pyreal_protocol::types::ObjDesc::default() {
        report_look(&body.driver);
    }
    if let Some(t) = table.filter(|t| t.0 != 0) {
        if !body.driver.set_motion_table(t) {
            return Err(format!("{t}: the motion table will not load"));
        }
    }
    if let Some(p) = spec.pose.placement {
        let d = &mut body.driver;
        d.part_array.set_placement_frame(p, &mut d.sequence);
    }
    // The object's scale on the driver and its parts, as the client sets a described one, before
    // the script fills its emitters.
    if (scale - 1.0).abs() > f32::EPSILON {
        body.driver.scale = scale;
        let s = pyreal_primitives::Vec3::new(scale, scale, scale);
        body.driver.part_array.set_scale_internal(s);
    }
    // Its default script (queued by its setup; a water golem's body is its emitters), run in its
    // idle long enough to fill them along the path its parts take.
    if let Some(t) = spec.pose.table {
        body.driver.script_table = Some(DataId(t));
    }
    if scripted {
        run(&mut body, spec.pose.preroll.unwrap_or(SCRIPT_PREROLL));
    }
    if let Some(i) = spec.pose.launch {
        // PlayScript Launch, which a server sends as it makes a spell projectile.
        let _ = body.driver.play_script_type(0x4, i);
    }
    for c in [style, motion].into_iter().flatten() {
        let err = body.command(c);
        if err != 0 {
            println!(
                "{setup}: {} refused with error {err:#04X}",
                c.name().unwrap_or("the command")
            );
        }
    }
    Ok(body)
}

/// Seconds a body's default script runs before the first frame is drawn.
const SCRIPT_PREROLL: f64 = 3.0;

/// Advances a body `seconds` with its scripts and emitters stepped along the way, so a moving
/// emitter's trail has no gap.
pub fn run(b: &mut Body, seconds: f64) {
    let mut left = seconds;
    while left > 1e-9 {
        let q = left.min(1.0 / 30.0);
        b.advance(q);
        run_scripts(b);
        left -= q;
    }
}

/// One step of a body's scripts and emitters, after its animation.
fn run_scripts(b: &mut Body) {
    b.driver.update_parts(&b.frame);
    b.driver.update_scripts();
    b.driver.update_particles(true);
    let _ = b.driver.take_events();
    let _ = b.driver.take_effects();
}

/// How body `b` shows `t` seconds into the clip, as its `pose` has it come and go: unseen until
/// it appears and eased in after; from its vanishing on, its emitters stopped and its model
/// dissolving out. Not `eased`, it shows whole when it appears and its model and particles go
/// at its vanishing, as retail shows a server object. Eased, a body hit with no impact of its
/// own dissolves out before it is hidden.
pub fn show(b: &mut Body, pose: &Pose, t: f64, eased: bool) {
    use pyreal_engine::appear::{Kind, Show, VANISH_SECONDS};
    #[allow(clippy::cast_possible_truncation)] // seconds of a clip
    let since = |at: f64| (t - at).max(0.0) as f32;
    if let Some(share) = pose.dissolve {
        // The ghost's age at which that share of its model is left out.
        let (mut lo, mut hi) = (0.0, VANISH_SECONDS);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if (Show::Going { age: mid }).left_out() < share {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        b.show = Show::Going { age: hi };
        return;
    }
    if let Some(at) = pose.hit.filter(|&at| eased && t >= at) {
        if !pyreal_engine::appear::hidden(&b.driver) {
            if since(at) < VANISH_SECONDS {
                b.show = Show::Going { age: since(at) };
                return;
            }
            b.driver.part_array.set_no_draw_internal(true);
            b.show = Show::Whole;
        }
    }
    if !eased {
        if pose.vanish.is_some_and(|at| t >= at) {
            b.driver.particles = pyreal_animation::particles::ParticleManager::new();
            b.show = Show::Going {
                age: VANISH_SECONDS,
            };
        } else if pose.appear.is_some_and(|at| t < at) {
            b.show = Show::coming(Kind::Item);
        } else {
            b.show = Show::Whole;
        }
        return;
    }
    if let Some(at) = pose.vanish.filter(|&at| t >= at) {
        if !matches!(b.show, Show::Going { .. }) {
            pyreal_engine::appear::let_go(&mut b.driver);
        }
        b.show = Show::Going { age: since(at) };
    } else if let Some(at) = pose.appear {
        let creature = b.driver.motion_table.table().is_some();
        let mut s = Show::coming(Kind::of(&b.driver, creature));
        if t >= at {
            s.step(since(at));
        }
        b.show = s;
    }
}

/// Body `b`'s impact: hidden as a spell's impact hides its piece, and its Explode script played.
/// `eased`, one with no Explode script of its own dissolves out first ([`show`]).
pub fn hit(b: &mut Body, eased: bool) {
    if !eased || pyreal_engine::appear::has_impact(&b.driver) {
        b.driver.part_array.set_no_draw_internal(true);
    }
    let _ = b
        .driver
        .play_script_type(pyreal_engine::appear::EXPLODE, 1.0);
}

/// Hands the bodies' live particles to the next frame, their pictures made ready first, and
/// places their lamps where they stand after the first `statics` of the engine's, as the client
/// places a creature's: its setup's, less those its emitters carry. Seen from `eye`.
pub fn gather(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    bodies: &[Body],
    statics: usize,
    eye: glam::Vec3,
) {
    engine.lamps.truncate(statics);
    for b in bodies {
        // A brew turning through the rainbow colours its smoke, fire and light with it, as the
        // client's.
        let colour = loader
            .pack()
            .filter(|_| b.skinned.is_none())
            .and_then(|p| p.rainbow(b.setup))
            .map(|p| pyreal_engine::pack::brew_colour(engine.renderer.clock, p));
        // A Rolling Death ball has no emitters, only what it sheds.
        // Nor does a swirl worn as a body.
        let rolling = pyreal_engine::rolling_death::element(&b.driver).is_some()
            || engine.particles.disc(&b.driver).is_some();
        // A model that wakes shows its effects and lights by its glow, as the client's.
        let glow = glow_of(b.object);
        let lit = glow.map_or(b.lit, |g| g > 0.0);
        if (!b.driver.particles.is_empty() || rolling) && glow != Some(0.0) {
            for g in engine.particles.missing_sprites(&b.driver) {
                pyreal_engine::particles::prepare_sprite(engine, loader, store, g);
            }
            for g in engine.particles.missing_boxes(&b.driver) {
                pyreal_engine::particles::prepare_box(&mut engine.particles, store, g);
            }
            if let Some(p) = engine.particles.missing_tint(&b.driver) {
                pyreal_engine::particles::prepare_tint(engine, store, p);
            }
            let own_lights = b.skinned.is_none()
                && loader
                    .pack()
                    .is_some_and(|p| p.model(b.setup).is_some() && p.lights(b.setup));
            let pools = loader.pools_of(store, b.setup);
            engine.particles.show = b.show;
            engine.particles.colour = colour;
            engine.particles.own_lights = own_lights;
            engine.particles.object = b.object;
            engine.particles.glow = glow.unwrap_or(1.0);
            engine.particles.gather(
                &b.driver,
                b.cell,
                glam::Vec3::ZERO,
                eye,
                b.shadow,
                false,
                pools,
            );
            engine.particles.show = pyreal_engine::appear::Show::Whole;
            engine.particles.colour = None;
            engine.particles.own_lights = false;
            engine.particles.glow = 1.0;
            engine.particles.object = 0;
        }
        if b.setup.0 != 0 {
            // A whole pack model that follows its part carries its lamps with it.
            let follows = loader
                .pack()
                .and_then(|p| p.model(b.setup))
                .and_then(|_| pyreal_engine::body::resting_part(store, b.setup))
                .and_then(|r| pyreal_engine::body::whole_with_part(&b.driver, r, b.driver.scale));
            let at =
                follows.unwrap_or_else(|| pyreal_engine::asset::object::frame_affine(&b.frame));
            let mut lamps = loader.lamps_at(store, b.setup, &at, b.cell, b.object, true, lit);
            if let Some(c) = colour {
                for l in &mut lamps {
                    l.colour = c;
                }
            }
            let shown = b.show.light() * glow.unwrap_or(1.0);
            // The pack's own lights stand for its emitters' fire and glow.
            let own_lights = b.skinned.is_none()
                && lit
                && loader
                    .pack()
                    .is_some_and(|p| p.model(b.setup).is_some() && p.lights(b.setup));
            let lamps = if own_lights {
                lamps
            } else {
                engine.particles.setup_lamps(&b.driver, lamps)
            };
            engine.lamps.extend(lamps.into_iter().map(|mut l| {
                pyreal_engine::appear::dim(&mut l, shown);
                l
            }));
        }
    }
}

/// The room holding `p`, one of the view's `block` before another block's dungeon laid over it.
pub fn cell_at(engine: &Engine, p: glam::Vec3, block: u16) -> u32 {
    let cells = &engine.cells;
    cells
        .cells()
        .into_iter()
        .find(|c| {
            c.id >> 16 == u32::from(block) && c.volume.as_ref().is_some_and(|v| v.contains(p, 0.0))
        })
        .and_then(|c| cells.slot_of(c.id))
        .or_else(|| cells.cell_at(p))
        .unwrap_or(pyreal_engine::cells::OUTSIDE)
}

/// Where `b`'s eyes are as it is placed now, in engine space, and the yaw it faces, the camera's
/// way of giving it: the game's in-head spot ([`pyreal_world_data::eye`]).
pub fn eyes(b: &mut Body) -> Option<(glam::Vec3, f32)> {
    let _ = b.pose();
    let placed = b.driver.placed_frame()?;
    let heading = pyreal_primitives::frame::get_heading(&placed);
    let at = pyreal_world_data::eye::eye_point(placed.origin, heading);
    Some((glam::Vec3::new(at.x, at.y, at.z), -heading.to_radians()))
}

/// Places `bodies` into the engine, each posed at its current time; the first `named` (the ones
/// the command line asked for) are reported one by one, the rest together.
pub fn place_all(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    bodies: &mut [Body],
    ids: &[(Option<u32>, Wake)],
    named: usize,
    block: u16,
) {
    let mut rest = (0, 0);
    for (k, b) in bodies.iter_mut().enumerate() {
        let o = b.frame.origin;
        let cell = cell_at(engine, glam::Vec3::new(o.x, o.y, o.z + 0.5), block);
        b.cell = cell;
        b.block = Some(block);
        let mut n = b.place(engine, loader, store);
        b.draw_skin(engine, loader);
        let (id, wake) = ids.get(k).copied().unwrap_or_default();
        let pick = id.unwrap_or(b.object);
        let packed = whole(engine, loader, store, b, (pick, wake), block);
        if packed {
            b.remove(&mut engine.scene);
            n = 0;
        }
        if k >= named {
            rest = (rest.0 + 1, rest.1 + n);
            continue;
        }
        let o = b.frame.origin;
        let setup = b
            .driver
            .part_array
            .setup
            .as_ref()
            .map_or(0, |s| s.parts.len());
        println!(
            "body at [{:.1}, {:.1}, {:.1}]: {setup} parts, {n} drawn{}{}{}",
            o.x,
            o.y,
            o.z,
            if b.shadow { ", a shadow" } else { "" },
            if b.skinned.is_some() {
                ", the art pack's body"
            } else {
                ""
            },
            if packed { ", the art pack's model" } else { "" },
        );
    }
    if rest.0 > 0 {
        println!(
            "{} of the place's objects stand as bodies, {} parts drawn",
            rest.0, rest.1
        );
    }
}

/// A body's whole model: its instance, its least scale, where its one part rests, and its pieces
/// where it is one that wakes.
type Whole = (u32, f32, Option<glam::Affine3A>, Option<Waker>);

/// A body's model that wakes: how far it had woken when placed, and the seconds since.
struct Waker {
    meshes: WakingMeshes,
    woken: Woken,
    from: Wake,
    clock: f32,
}

impl Waker {
    /// Draws its pieces, and the still part `i`, `dt` seconds on.
    fn draw(&mut self, engine: &mut Engine, b: &Body, frame: glam::Affine3A, i: u32, dt: f32) {
        self.clock += dt;
        let state = self.from.state(&self.meshes.model, self.clock);
        self.woken.set(&self.meshes.model, state);
        let left = b.show.left_out();
        let word = pyreal_engine::scene::faded(b.cell, 0.0);
        self.woken
            .draw(engine, &self.meshes, frame, (b.object, word, left));
        let sway = pyreal_engine::appear::show_word(left, self.woken.glow());
        engine.scene.set_sway(i, sway);
    }
}

/// How much body number `object`'s model glows, where it is one that wakes.
fn glow_of(object: u32) -> Option<f32> {
    WHOLE.with(|w| Some(w.borrow().get(&object)?.3.as_ref()?.woken.glow()))
}

std::thread_local! {
    /// Each body drawn whole as the pack's model, by its object number.
    static WHOLE: std::cell::RefCell<std::collections::HashMap<u32, Whole>> =
        std::cell::RefCell::default();
}

/// Where a body drawn whole stands, at `least` scale or more.
fn whole_frame(b: &Body, least: f32, rest: Option<glam::Affine3A>) -> glam::Affine3A {
    let scale = b.driver.scale.max(least);
    // A one-part body's model follows its part as its motion table turns it.
    rest.and_then(|rest| pyreal_engine::body::whole_with_part(&b.driver, rest, scale))
        .unwrap_or_else(|| {
            pyreal_engine::asset::object::frame_affine(&b.frame)
                * glam::Affine3A::from_scale(glam::Vec3::splat(scale))
        })
}

/// Draws a body the pack has a model for whole as that model, at the body's scale, as the client
/// draws a server's object, its look picked by `pick`; whether it did.
fn whole(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    b: &Body,
    (pick, wake): (u32, Wake),
    block: u16,
) -> bool {
    if b.skinned.is_some() {
        return false;
    }
    let Some(mesh) = loader.pack_object(engine, store, b.setup, pick, Some(block)) else {
        return false;
    };
    let wakes = loader.pack_waking(engine, store, b.setup, pick, Some(block));
    let mesh = wakes.as_ref().map_or(mesh, |w| w.still);
    let least = loader.pack_least_scale(store, b.setup, pick, Some(block));
    let rest = pyreal_engine::body::resting_part(store, b.setup);
    let frame = whole_frame(b, least, rest);
    let word = pyreal_engine::scene::faded(b.cell, 0.0);
    let Ok(i) = engine.scene.add_dynamic(pyreal_engine::scene::Instance::at(
        mesh, frame, b.object, word,
    )) else {
        return false;
    };
    let waker = wakes.map(|meshes| {
        let mut w = Waker {
            meshes,
            woken: Woken::new(false),
            from: wake,
            clock: 0.0,
        };
        w.draw(engine, b, frame, i, 0.0);
        w
    });
    WHOLE.with(|w| w.borrow_mut().insert(b.object, (i, least, rest, waker)));
    true
}

/// Moves each body's whole model with it, as the client poses it each frame, `seconds` on, and
/// takes it away once its parts are hidden.
fn pose_whole(engine: &mut Engine, b: &Body, seconds: f64) {
    WHOLE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((i, least, rest, waker)) = w.get_mut(&b.object) else {
            return;
        };
        if pyreal_engine::body::whole_hidden(&b.driver) {
            engine.scene.remove_instance(*i);
            if let Some(w) = waker {
                w.woken.remove(engine);
            }
            w.remove(&b.object);
        } else {
            let frame = whole_frame(b, *least, *rest);
            engine.scene.set_transform(*i, frame);
            if let Some(w) = waker {
                #[allow(clippy::cast_possible_truncation)]
                w.draw(engine, b, frame, *i, seconds as f32);
            }
        }
    });
}

/// Advances every body `seconds` and moves its parts, placing again a body whose hidden part
/// shows.
pub fn advance(
    engine: &mut Engine,
    loader: &mut AssetLoader,
    store: &RetailDatStore,
    bodies: &mut [Body],
    poses: &[Pose],
    seconds: f64,
) {
    for k in 0..bodies.len() {
        hold(bodies, poses, k);
        let b = &mut bodies[k];
        b.advance(seconds);
        run_scripts(b);
        if b.update(&mut engine.scene) {
            b.place(engine, loader, store);
        }
        pose_whole(engine, b, seconds);
        b.draw_skin(engine, loader);
    }
    stand(engine, bodies);
}

/// Puts body `k` where its holder's hand is, when it is held.
pub fn hold(bodies: &mut [Body], poses: &[Pose], k: usize) {
    let Some((holder, location)) = poses.get(k).and_then(|p| p.held) else {
        return;
    };
    let (before, rest) = bodies.split_at_mut(k);
    let (Some(h), Some(b)) = (before.get(holder), rest.first_mut()) else {
        return;
    };
    let array = &h.driver.part_array;
    let Some(at) = array
        .setup
        .as_ref()
        .and_then(|s| s.holding_locations.get(&location))
    else {
        return;
    };
    let parts: Vec<Frame> = array.parts.iter().map(|p| p.pos).collect();
    b.frame = pyreal_client_runtime::models::child_frame(&h.frame, &parts, at);
    b.cell = h.cell;
}

/// Tells the engine where the bodies stand, for the water, the grass and the cobwebs, and where
/// the shadows among them pool their darkness.
pub fn stand(engine: &mut Engine, bodies: &[Body]) {
    let feet = |b: &Body| glam::Vec3::new(b.frame.origin.x, b.frame.origin.y, b.frame.origin.z);
    engine.bodies = bodies.iter().map(feet).collect();
    engine.umbrae = bodies.iter().filter(|b| b.shadow).map(feet).collect();
}
