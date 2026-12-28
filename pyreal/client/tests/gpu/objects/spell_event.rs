//! A live event as the client works through one: monsters and players fighting in a crowd with a
//! hundred spells in the air, sent as the server sends them, timed step by step. Every message
//! goes in as an encrypted datagram and through the client's own frame: the network, the object
//! tables, physics and collision, motions, scripts, particles, sound, chat and the interface, then
//! the drawing. Fixture: the retail dats, a graphics device and the recorded sessions' players.

use pyreal_client::app::App;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::perf_capture::STEP_COLUMNS;
use pyreal_client_runtime::platform::clock::HEADLESS_STEP;
use pyreal_client_runtime::report::PresentWork;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_primitives::num::math::{cosf, sinf};
use pyreal_primitives::{AssetSource, CellId, DataId, LandblockId, ObjectId, Vec3};
use pyreal_protocol::movement as m;
use pyreal_protocol::objects::{
    EffectsPlayScriptType, ItemCreateObject, ItemDeleteObject, ItemSetState, LoginCreatePlayer,
    ObjectCreatePayload,
};
use pyreal_protocol::types::physicsdesc::{flags, PhysicsEventStamp};
use pyreal_protocol::types::{Frame, Origin, PositionWire, Quat};
use pyreal_protocol::{Message, Opcode};

use crate::common::gpu_lock;
use crate::net::late_receivers::{recorded, Peer};

/// The land of 26 December 2026's event at Qalaba'r, and the middle of its crowd.
const BLOCK: u32 = 0x8F0C;
const MIDDLE: (f32, f32) = (36.0, 84.0);

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const PLAYERS: u32 = 0x5000_0100;
const MONSTERS: u32 = 0x8000_1000;
const BOLTS: u32 = 0x8100_0000;
const WEAPONS: u32 = 0x8200_0000;
const WANDS: u32 = 0x8280_0000;
const CORPSES: u32 = 0x8300_0000;

/// A kind of monster as its server describes it.
struct Kind {
    name: &'static str,
    setup: u32,
    motions: u32,
    sounds: u32,
    scripts: u32,
    scale: f32,
    /// Its clothing table, palette template, shade and base palette.
    dress: Option<(u32, u32, f64, u32)>,
    armed: bool,
}

const fn kind(
    name: &'static str,
    [setup, motions, sounds, scripts]: [u32; 4],
    scale: f32,
    dress: Option<(u32, u32, f64, u32)>,
    armed: bool,
) -> Kind {
    Kind {
        name,
        setup,
        motions,
        sounds,
        scripts,
        scale,
        dress,
        armed,
    }
}

/// The waves' monsters, two kinds a wave.
#[rustfmt::skip]
const KINDS: [Kind; 10] = [
    kind("Fire Elemental", [0x0200_06A3, 0x0900_008F, 0x2000_0056, 0x3400_0075], 1.7, None, false),
    kind("Hea Kanokeh", [0x0200_1410, 0x0900_000A, 0x2000_0013, 0x3400_0026], 1.3, Some((0x1000_061E, 28, 0.571, 0x0400_1E51)), true),
    kind("Drudge Ravener", [0x0200_07DD, 0x0900_0008, 0x2000_0007, 0x3400_001A], 1.3, Some((0x1000_0209, 39, 0.5, 0x0400_0F6C)), true),
    kind("Banderling Bandit", [0x0200_0E08, 0x0900_0007, 0x2000_0005, 0x3400_0017], 1.3, Some((0x1000_0410, 46, 0.5, 0x0400_1425)), true),
    kind("Olthoi Warrior", [0x0200_0AAA, 0x0900_0002, 0x2000_000D, 0x3400_0021], 1.3, None, false),
    kind("Gotrok Juggernaut", [0x0200_0A0B, 0x0900_0006, 0x2000_000A, 0x3400_001E], 1.0, Some((0x1000_048A, 14, 0.5, 0x0400_10C6)), true),
    kind("Umbris Shadow", [0x0200_071B, 0x0900_0093, 0x2000_0002, 0x3400_0063], 0.8, Some((0x1000_019F, 39, 0.5, 0x0400_007E)), true),
    kind("Skeleton Wraith", [0x0200_0059, 0x0900_0025, 0x2000_001E, 0x3400_0025], 1.0, None, true),
    kind("Frost Golem", [0x0200_07D7, 0x0900_0081, 0x2000_009B, 0x3400_005A], 1.1, None, false),
    kind("Virindi Paradox", [0x0200_0F47, 0x0900_0028, 0x2000_0012, 0x3400_0029], 1.0, Some((0x1000_0481, 39, 0.1, 0x0400_150A)), false),
];
/// The weapon the armed ones hold, and the right hand.
const WEAPON: u32 = 0x0200_012B;
const RIGHT_HAND: u32 = 1;
/// How long a monster lies before its corpse takes its place, seconds.
const FALL: f64 = 2.0;

/// A war spell's setup, script table and scale, one of each element.
const SPELLS: [(u32, u32, f32); 7] = [
    (0x0200_040D, 0x3400_0005, 1.0),
    (0x0200_03F4, 0x3400_0006, 0.4),
    (0x0200_03F6, 0x3400_000B, 0.5),
    (0x0200_03FA, 0x3400_0009, 1.0),
    (0x0200_03F0, 0x3400_0007, 1.0),
    (0x0200_03FC, 0x3400_0008, 0.5),
    (0x0200_03F3, 0x3400_0009, 0.4),
];
/// A spell's state in flight, and once it has hit: ethereal, unseen, its light out.
const FLYING: u32 = 0x0002_0B48;
const SPENT: u32 = 0x40 | 0x4 | 0x10 | 0x20 | 0x100;
/// The play scripts of a spell's start and its hit.
const LAUNCH: i32 = 4;
const EXPLODE: i32 = 5;
/// How long the server keeps a spell that has hit, seconds.
const KEPT: f64 = 5.0;
/// How long a corpse lies, seconds.
const LIES: f64 = 20.0;

/// Motion commands, as the wire's 16-bit indices.
const READY: u16 = 0x0003;
const DEAD: u16 = 0x0011;
const RUN: u16 = 0x0007;
const CASTS: [u16; 4] = [0x002B, 0x0032, 0x0034, 0x0030];
const ATTACKS: [u16; 3] = [0x0062, 0x0063, 0x0064];
const HAND_COMBAT: u16 = 0x003C;
const MAGIC: u16 = 0x0049;

/// Repeatable numbers.
struct Rolls(u64);

impl Rolls {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        #[allow(clippy::cast_precision_loss)]
        let v = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
        v
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    fn below(&mut self, n: usize) -> usize {
        let _ = self.unit();
        usize::try_from(self.0 >> 33).expect("a word") % n
    }
}

struct Body {
    id: ObjectId,
    monster: bool,
    home: (f32, f32),
    turn: f32,
    stamp: u16,
    next_place: f64,
    next_motion: f64,
    running: bool,
}

impl Body {
    /// Where it walks its round at `now`, and how far round it is.
    #[allow(clippy::cast_possible_truncation)]
    fn stands(&self, now: f64) -> ((f32, f32), f32) {
        let speed = if self.monster { 0.5 } else { 0.15 };
        let angle = self.turn + (now * speed) as f32;
        let (x, y) = self.home;
        ((x + 2.0 * cosf(angle), y + 2.0 * sinf(angle)), angle)
    }
}

struct Bolt {
    id: ObjectId,
    by: Option<ObjectId>,
    hits: f64,
}

/// A wave's monster: how it looks, where it stands, and when it dies or, dead, becomes a corpse.
struct Doomed {
    id: ObjectId,
    look: ObjectCreatePayload,
    at: f64,
    fallen: bool,
}

struct Event {
    app: App,
    /// The crowd's middle, and how much wider it stands than the event's own.
    middle: (f32, f32),
    spread: f32,
    /// Whether the crowd came by [`Self::gather`].
    gathered: bool,
    /// Players whose spells start inside something solid, who throw no more.
    blocked: std::collections::BTreeSet<ObjectId>,
    peer: Peer,
    rolls: Rolls,
    now: f64,
    bodies: Vec<Body>,
    flying: Vec<Bolt>,
    spent: Vec<Bolt>,
    in_flight: usize,
    made: u32,
    next_chat: f64,
    doomed: Vec<Doomed>,
    spawned: u32,
}

/// `k` as the server describes one, dressed.
fn monster(k: &Kind) -> ObjectCreatePayload {
    let mut p = ObjectCreatePayload::default();
    let d = &mut p.physicsdesc;
    d.bitfield = flags::SETUP | flags::MTABLE | flags::STABLE | flags::PETABLE | flags::OBJSCALE;
    d.state = 0x408;
    d.setup_id = Some(k.setup);
    d.mtable_id = Some(k.motions);
    d.stable_id = Some(k.sounds);
    d.phstable_id = Some(k.scripts);
    d.object_scale = Some(k.scale);
    p.wdesc.name = k.name.into();
    p.wdesc.obj_type = 0x10;
    p.wdesc.bitfield = 0x14;
    if let Some(dress) = k.dress {
        p.objdesc = dressed(DataId(k.setup), dress);
    }
    p
}

/// `setup` in a clothing table's palette template, as the server dresses a creature.
fn dressed(
    setup: DataId,
    (clothing, template, shade, palette): (u32, u32, f64, u32),
) -> pyreal_protocol::types::ObjDesc {
    use pyreal_assets::{material::PaletteSet, ClothingTable, Decode};
    use pyreal_protocol::types::objdesc as wire;
    let store = super::common::retail_store();
    let read = |id: DataId| store.read(id).expect("in the dats");
    let id = DataId(clothing);
    let mut table = ClothingTable::decode_payload_in(store.era_of(id), id, &read(id))
        .expect("a clothing table");
    table.clothing_bases.entry(setup).or_default();
    let mut palettes = |id: DataId| {
        PaletteSet::decode_payload_in(store.era_of(id), id, &read(id))
            .expect("a palette set")
            .palette_ids
    };
    let mut od = pyreal_animation::parts::ObjDesc::default();
    pyreal_chargen::dress::build_obj_desc(&table, setup, template, shade, &mut palettes, &mut od);
    // A whole palette's 256 is the wire's 0.
    let byte = |v: u32| u8::try_from(v % 256).expect("a byte");
    pyreal_protocol::types::ObjDesc {
        palette_id: palette,
        subpalettes: od
            .subpalettes
            .iter()
            .map(|r| wire::Subpalette {
                sub_id: r.palette_set.0,
                offset: byte(r.offset),
                num_colors: byte(r.length),
            })
            .collect(),
        texture_changes: od
            .texture_changes
            .iter()
            .map(|c| wire::TextureMapChange {
                part_index: byte(c.part_index),
                old_tex_id: c.old_texture.0,
                new_tex_id: c.new_texture.0,
            })
            .collect(),
        anim_part_changes: od
            .part_changes
            .iter()
            .map(|c| wire::AnimPartChange {
                part_index: byte(c.part_index),
                part_id: c.part_id.0,
            })
            .collect(),
    }
}

/// The look of the `k`th player: a recorded one's, and past those one's clothes in another's colours.
fn player_look(looks: &[ObjectCreatePayload], k: usize) -> ObjectCreatePayload {
    let n = looks.len();
    let mut p = looks[k % n].clone();
    if k >= n {
        let colours = &looks[(k + k / n) % n].objdesc;
        p.objdesc.palette_id = colours.palette_id;
        p.objdesc.subpalettes.clone_from(&colours.subpalettes);
    }
    p
}

fn facing(heading: f32) -> Quat {
    let half = (heading - std::f32::consts::FRAC_PI_2) / 2.0;
    Quat {
        w: cosf(half),
        x: 0.0,
        y: 0.0,
        z: sinf(half),
    }
}

/// The outdoor cell that holds (`x`, `y`), metres from the corner of the event's block, and the
/// place in that cell's own block.
fn cell(x: f32, y: f32) -> (u32, f32, f32) {
    let part = |v: f32, block: u32| {
        let of = pyreal_primitives::num::floor_to_i32(v / 192.0);
        #[allow(clippy::cast_precision_loss)]
        let within = v - of as f32 * 192.0;
        let at = u32::try_from(pyreal_primitives::num::floor_to_i32(within / 24.0)).unwrap_or(0);
        let block = block.checked_add_signed(of).expect("a block on the map");
        (block, at.min(7), within)
    };
    let (bx, cx, x) = part(x, BLOCK >> 8);
    let (by, cy, y) = part(y, BLOCK & 0xFF);
    ((bx << 24) | (by << 16) | (cx * 8 + cy + 1), x, y)
}

fn ground(app: &App, x: f32, y: f32) -> f32 {
    let character = app.world_state().and_then(|w| w.character.as_ref());
    let world = &character.expect("a body").world;
    let (id, x, y) = cell(x, y);
    let land = world
        .land()
        .landblock(LandblockId(u16::try_from(id >> 16).expect("a block")))
        .expect("the event's land");
    let poly = land
        .find_terrain_poly(
            u16::try_from(id & 0xFFFF).expect("a cell"),
            Vec3::new(x, y, 0.0),
        )
        .expect("land under the event");
    let n = poly.plane.normal;
    -(poly.plane.d + n.x * x + n.y * y) / n.z
}

fn place(app: &App, x: f32, y: f32, up: f32, heading: f32) -> PositionWire {
    let z = ground(app, x, y) + up;
    let (objcell_id, x, y) = cell(x, y);
    PositionWire {
        objcell_id,
        frame: Frame {
            origin: Vec3::new(x, y, z).into(),
            orientation: facing(heading),
        },
    }
}

/// The run's preferences file: `PYREAL_EVENT_PREFS`, with the quality preset `PYREAL_EVENT_PRESET`
/// names set in it.
fn settings() -> Option<std::path::PathBuf> {
    use pyreal_client_contract::options::{fidelity, store};
    use pyreal_client_contract::persist::preferences::UserPreferences;
    let file = std::env::var_os("PYREAL_EVENT_PREFS").map(std::path::PathBuf::from);
    let Ok(name) = std::env::var("PYREAL_EVENT_PRESET") else {
        return file;
    };
    let file = file.expect("PYREAL_EVENT_PREFS, a file to set the preset in");
    let preset = fidelity::PRESETS
        .into_iter()
        .find(|p| p.name() == name)
        .expect("a quality preset");
    let mut ini = std::fs::read(&file).map_or_else(
        |_| UserPreferences::default(),
        |b| UserPreferences::from_bytes(&b).expect("preferences"),
    );
    for (name, value) in preset.values() {
        let (section, key) = name.rsplit_once('.').expect("a section");
        ini.write_profile_string(section, key, &store::convert_to_string(name, &value));
    }
    std::fs::write(&file, ini.to_bytes()).expect("the preferences written");
    Some(file)
}

impl Event {
    fn new() -> Self {
        let mut args: Vec<String> = ["--headless", "--dat-dir"].map(str::to_owned).to_vec();
        args.push(pyreal_dat::testing::dat_dir().display().to_string());
        if let Some(p) = settings() {
            args.push("--prefs".into());
            args.push(p.to_string_lossy().into_owned());
        }
        let mut cfg = Config::from_args_and_prefs_at(&args, std::path::Path::new(""))
            .expect("the run's settings");
        let size = std::env::var("PYREAL_EVENT_SIZE").unwrap_or_else(|_| "1280x720".into());
        let (w, h) = size.split_once('x').expect("a size");
        cfg.width = w.parse().expect("a width");
        cfg.height = h.parse().expect("a height");
        cfg.ui = true;
        // Named and never reached, so the interface shows this player and not its sample one.
        cfg.host = "127.0.0.1".into();
        cfg.connect = false;
        cfg.landblock = u16::try_from(BLOCK).expect("a block");
        cfg.base_pack = std::env::var_os("PYREAL_BASE_PACK").map(std::path::PathBuf::from);
        let scene = SceneConfig {
            landblock: cfg.landblock,
            land_radius: cfg.land_radius,
            scenery_radius: cfg.scenery_radius,
            render: cfg.render,
            character: true,
            time_of_day: Some(0.5),
            ..SceneConfig::default()
        };
        let mut app = App::new(cfg).expect("a headless App over the retail dats");
        app.start_shell().expect("the interface");
        // The built-in plugins and automation look at every frame, switched off as at the event.
        pyreal_client::plugins::DesktopPlugins::default().install(&mut app);
        app.load_static_scene(scene).expect("the event's land");
        let ui = &mut app.shell_mut().horizon_mut().expect("the interface").ui;
        ui.screen = pyreal_horizon::ui::Screen::Game;
        ui.options.screen = pyreal_horizon::options::StartScreen::Game;
        ui.options.key_layout = Some(pyreal_horizon::options::KeyLayout::Modern);
        // Played as the windowed client plays, not as a capture that waits for everything.
        app.renderer_mut().bridge.as_mut().expect("a bridge").settle = false;
        assert!(app.frame());
        let (peer, mut net) = Peer::new();
        // Logged in: the login's own tries end the link after forty seconds.
        net.assume_connected();
        app.attach_replay_network(net).expect("a server's end");
        let mut event = Self {
            app,
            middle: MIDDLE,
            spread: 1.0,
            gathered: false,
            blocked: std::collections::BTreeSet::new(),
            peer,
            rolls: Rolls(0x9E37_79B9_7F4A_7C15),
            now: 0.0,
            bodies: Vec::new(),
            flying: Vec::new(),
            spent: Vec::new(),
            in_flight: 0,
            made: 0,
            next_chat: 0.0,
            doomed: Vec::new(),
            spawned: 0,
        };
        event.player();
        event
    }

    fn send<M: Message>(&mut self, queue: u16, m: &M) {
        let blob = pyreal_protocol::write_blob(m).expect("a message");
        self.peer.send(&mut self.app, queue, blob);
    }

    /// The player, a recorded one's looks, at the crowd's edge looking in.
    fn player(&mut self) {
        let (x, y) = (MIDDLE.0, MIDDLE.1 - 22.0);
        let at = place(&self.app, x, y, 0.0, std::f32::consts::FRAC_PI_2);
        let world = self.app.probe_mut().world_state_mut().expect("a world");
        let body = world.character.as_mut().expect("a body");
        let to = pyreal_primitives::Position {
            cell: CellId(at.objcell_id),
            frame: pyreal_primitives::Frame {
                origin: at.frame.origin.into(),
                ..Default::default()
            },
        };
        assert!(
            body.world.enter_world(body.handle, &to),
            "the player stands there"
        );
        let mut p = super::burst::dressed_bodies().swap_remove(0);
        p.physicsdesc.position = Some(at);
        self.send(10, &LoginCreatePlayer { player_id: PLAYER });
        self.create(PLAYER, p);
        // What puts the client in the world and lets the interface's messages through.
        let described = recorded("fellowship-one-vassal", Opcode::LOGIN_PLAYER_DESCRIPTION)
            .pop()
            .expect("a recorded player description");
        self.peer.replay(&mut self.app, described);
        for _ in 0..30 {
            assert!(self.app.frame());
        }
    }

    fn create(&mut self, id: ObjectId, mut p: ObjectCreatePayload) {
        p.id = id;
        p.physicsdesc.bitfield |= flags::POSITION | flags::TIMESTAMPS;
        p.physicsdesc.bitfield &= !(flags::PARENT | flags::CHILDREN | flags::MOVEMENT);
        p.physicsdesc.state &= !pyreal_physics::PhysicsState::HIDDEN_PS;
        p.physicsdesc.parent = None;
        p.physicsdesc.children = None;
        p.physicsdesc.movement = None;
        p.physicsdesc.timestamps = pyreal_protocol::types::PhysicsTimestamps {
            instance: 1,
            ..Default::default()
        };
        self.send(10, &ItemCreateObject(p));
    }

    /// `monsters` of the event's two kinds in the middle and `players` round them.
    fn crowd(&mut self, monsters: u32, players: u32) {
        let looks = super::burst::dressed_bodies();
        for k in 0..monsters + players {
            let monster = k < monsters;
            let a = self.rolls.between(0.0, std::f32::consts::TAU);
            let d = if monster {
                9.0 * self.spread * self.rolls.unit().sqrt()
            } else {
                self.spread * self.rolls.between(15.0, 21.0)
            };
            let home = (self.middle.0 + d * cosf(a), self.middle.1 + d * sinf(a));
            let id = ObjectId(if monster {
                MONSTERS + k
            } else {
                PLAYERS + k - monsters
            });
            let mut p = if monster {
                let mut p = ObjectCreatePayload::default();
                let (setup, motions, sounds, scripts, scale, name) = if k % 2 == 0 {
                    (
                        0x0200_06A3,
                        0x0900_008F,
                        0x2000_0056,
                        0x3400_0075,
                        1.7,
                        "Fire Elemental",
                    )
                } else {
                    (
                        0x0200_1410,
                        0x0900_000A,
                        0x2000_0013,
                        0x3400_0026,
                        1.0,
                        "Tumerok Warrior",
                    )
                };
                let d = &mut p.physicsdesc;
                d.bitfield =
                    flags::SETUP | flags::MTABLE | flags::STABLE | flags::PETABLE | flags::OBJSCALE;
                d.state = 0x408;
                d.setup_id = Some(setup);
                d.mtable_id = Some(motions);
                d.stable_id = Some(sounds);
                d.phstable_id = Some(scripts);
                d.object_scale = Some(scale);
                p.wdesc.name = name.into();
                p.wdesc.obj_type = 0x10;
                p.wdesc.bitfield = 0x14;
                p
            } else {
                player_look(&looks, usize::try_from(k - monsters).expect("a count"))
            };
            p.physicsdesc.position = Some(place(&self.app, home.0, home.1, 0.0, a));
            self.create(id, p);
            let (next_place, next_motion) = (
                self.now + f64::from(self.rolls.unit()),
                self.now + f64::from(self.rolls.unit()) * 2.0,
            );
            self.bodies.push(Body {
                id,
                monster,
                home,
                turn: a,
                stamp: 1,
                next_place,
                next_motion,
                running: false,
            });
        }
    }

    /// `players` standing round where `monsters` will fight, as close together as at the event
    /// however many come, the player at the crowd's edge. Each is a sight of its own, armed.
    fn gather(&mut self, monsters: u32, players: u32) {
        #[allow(clippy::cast_precision_loss)]
        let times = (monsters + players) as f32 / 61.0;
        self.spread = times.sqrt().max(1.0);
        self.middle = (MIDDLE.0, MIDDLE.1 + 22.0 * (self.spread - 1.0));
        self.crowd(0, players);
        self.gathered = true;
        for k in 0..players {
            self.arm(ObjectId(PLAYERS + k), ObjectId(WANDS + k), "Wand");
        }
    }

    /// `id` comes in `holder`'s right hand.
    fn arm(&mut self, holder: ObjectId, id: ObjectId, name: &str) {
        let mut p = ObjectCreatePayload {
            id,
            ..Default::default()
        };
        let d = &mut p.physicsdesc;
        d.bitfield = flags::SETUP | flags::PARENT | flags::ANIMFRAME | flags::TIMESTAMPS;
        d.timestamps.instance = 1;
        d.setup_id = Some(WEAPON);
        d.parent = Some((holder, RIGHT_HAND));
        d.animframe_id = Some(1);
        p.wdesc.name = name.into();
        self.send(10, &ItemCreateObject(p));
    }

    /// In a gathered crowd, a spell of `speed` from in front of a player at a monster: the heading
    /// it comes from, where it starts and how long it flies, with the player.
    #[allow(clippy::type_complexity)]
    fn aim(&mut self, speed: f32) -> Option<(ObjectId, (f32, f32, f32, f32))> {
        if !self.gathered {
            return None;
        }
        let one = |event: &mut Self, monster: bool| {
            let of: Vec<_> = event
                .bodies
                .iter()
                .filter(|b| b.monster == monster && !event.blocked.contains(&b.id))
                .map(|b| (b.id, b.stands(event.now).0))
                .collect();
            (!of.is_empty()).then(|| of[event.rolls.below(of.len())])
        };
        let ((by, (x, y)), (_, (tx, ty))) = (one(self, false)?, one(self, true)?);
        let far = ((tx - x).powi(2) + (ty - y).powi(2)).sqrt().max(2.0);
        let (dx, dy) = ((tx - x) / far, (ty - y) / far);
        let heading = pyreal_primitives::num::math::atan2f(-dy, -dx);
        let from = (heading, x + 1.5 * dx, y + 1.5 * dy, (far - 1.5) / speed);
        Some((by, from))
    }

    /// One spell thrown from the players' ring across the crowd.
    fn throw(&mut self, already: f32) {
        let kind = usize::try_from(self.made).expect("a count") % SPELLS.len();
        let (setup, scripts, scale) = SPELLS[kind];
        self.made += 1;
        let id = ObjectId(BOLTS + self.made);
        let a = self.rolls.between(0.0, std::f32::consts::TAU);
        let side = self.rolls.between(-6.0, 6.0);
        let speed = self.rolls.between(14.0, 18.0);
        let life = self.rolls.between(0.8, 1.6);
        let from = 19.0 - speed * life * already;
        let (x, y) = (
            self.middle.0 + from * cosf(a) - side * sinf(a),
            self.middle.1 + from * sinf(a) + side * cosf(a),
        );
        let aimed = self.aim(speed);
        let by = aimed.map(|(by, _)| by);
        let (a, x, y, life) = aimed.map_or((a, x, y, life), |(_, from)| from);
        let up = self.rolls.between(1.0, 2.2);
        let mut p = ObjectCreatePayload::default();
        let d = &mut p.physicsdesc;
        d.bitfield = flags::SETUP | flags::PETABLE | flags::OBJSCALE | flags::VELOCITY;
        d.state = FLYING;
        d.setup_id = Some(setup);
        d.phstable_id = Some(scripts);
        d.object_scale = Some(scale);
        d.velocity = Some(Vec3::new(-speed * cosf(a), -speed * sinf(a), 0.0).into());
        d.position = Some(place(&self.app, x, y, up, a + std::f32::consts::PI));
        p.wdesc.name = "Bolt".into();
        self.create(id, p);
        let intensity = [0.6, 0.8, 1.0][self.rolls.below(3)];
        self.send(
            10,
            &EffectsPlayScriptType {
                id,
                script_type: LAUNCH,
                intensity,
            },
        );
        self.flying.push(Bolt {
            id,
            by,
            hits: self.now + f64::from(life * (1.0 - already)),
        });
    }

    /// Spells that reach their targets, as the server ends them, and new ones in their places.
    fn spells(&mut self) {
        let now = self.now;
        let (hit, on): (Vec<_>, Vec<_>) = std::mem::take(&mut self.flying)
            .into_iter()
            .partition(|b| b.hits <= now);
        self.flying = on;
        for b in hit {
            self.send(
                10,
                &ItemSetState {
                    id: b.id,
                    state: SPENT,
                    timestamps: PhysicsEventStamp {
                        instance: 1,
                        event: 1,
                    },
                },
            );
            self.send(
                10,
                &EffectsPlayScriptType {
                    id: b.id,
                    script_type: EXPLODE,
                    intensity: 0.8,
                },
            );
            self.send(
                10,
                &pyreal_protocol::movement::MovementVectorUpdate {
                    id: b.id,
                    timestamps: PhysicsEventStamp {
                        instance: 1,
                        event: 1,
                    },
                    ..Default::default()
                },
            );
            // Blood from whoever it hit.
            if !self.bodies.is_empty() {
                let k = self.rolls.below(self.bodies.len());
                let id = self.bodies[k].id;
                self.send(
                    10,
                    &EffectsPlayScriptType {
                        id,
                        script_type: 0x1C,
                        intensity: 0.5,
                    },
                );
            }
            self.spent.push(Bolt {
                id: b.id,
                by: b.by,
                hits: now + KEPT,
            });
        }
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.spent)
            .into_iter()
            .partition(|b| b.hits <= now);
        self.spent = kept;
        for b in gone {
            self.send(
                10,
                &ItemDeleteObject {
                    id: b.id,
                    instance_sequence: 1,
                },
            );
        }
        while self.flying.len() < self.in_flight {
            self.throw(0.0);
        }
    }

    /// The crowd's moves: places twice a second, a new motion every second or two.
    fn moves(&mut self) {
        for k in 0..self.bodies.len() {
            let ((x, y), angle) = self.bodies[k].stands(self.now);
            let heading = angle + std::f32::consts::FRAC_PI_2;
            if self.bodies[k].next_place <= self.now {
                let b = &mut self.bodies[k];
                b.next_place += 0.5;
                b.stamp += 1;
                let (id, stamp) = (b.id, b.stamp);
                let q = facing(heading);
                let z = ground(&self.app, x, y);
                let (objcell_id, x, y) = cell(x, y);
                let origin = Vec3::new(x, y, z);
                self.send(
                    10,
                    &m::MovementPositionEvent {
                        id,
                        position: m::PositionPack {
                            flags: m::position_flags::IS_GROUNDED
                                | m::position_flags::ORIENTATION_HAS_NO_X
                                | m::position_flags::ORIENTATION_HAS_NO_Y,
                            origin: Origin {
                                objcell_id,
                                origin: origin.into(),
                            },
                            orientation: q,
                            instance_timestamp: 1,
                            position_timestamp: stamp,
                            ..Default::default()
                        },
                    },
                );
            }
            if self.bodies[k].next_motion <= self.now {
                let wait = f64::from(self.rolls.between(0.8, 1.8));
                let act = self.rolls.below(4);
                let b = &mut self.bodies[k];
                b.next_motion = self.now + wait;
                b.stamp += 1;
                b.running = !b.running;
                let (id, stamp, monster, running) = (b.id, b.stamp, b.monster, b.running);
                let style = if monster { HAND_COMBAT } else { MAGIC };
                let mut state = m::InterpretedMotionState {
                    current_style: Some(style),
                    ..Default::default()
                };
                if running {
                    state.forward_command = Some(RUN);
                    state.forward_speed = Some(1.2);
                } else if monster {
                    state.forward_command = Some(READY);
                    state.actions.push(m::MotionAction {
                        command_index: ATTACKS[act % 3],
                        stamp_and_autonomy: stamp & 0x7FFF,
                        speed: 1.0,
                    });
                } else {
                    state.forward_command = Some(CASTS[act]);
                }
                self.motion(id, stamp, style, state);
                if !monster && !running {
                    let sender_name = format!("Defender {}", id.0 & 0xFF);
                    self.send(
                        9,
                        &pyreal_protocol::comms::CommunicationHearSpeech {
                            message: "Zojak Quafeth".into(),
                            sender_name,
                            sender_id: id,
                            text_type: 0x11,
                        },
                    );
                }
            }
        }
    }

    fn motion(&mut self, id: ObjectId, stamp: u16, style: u16, state: m::InterpretedMotionState) {
        let movement = m::MovementSetObjectMovement::encode_movement(&m::MovementBuffer {
            movement_timestamp: stamp,
            server_control_timestamp: 1,
            autonomous: false,
            body: m::MovementBody {
                current_style: style,
                interpreted: Some(state),
                ..Default::default()
            },
        })
        .expect("a motion");
        self.send(
            10,
            &m::MovementSetObjectMovement {
                id,
                instance_sequence: 1,
                movement,
            },
        );
    }

    /// `n` monsters of wave `wave`'s two kinds at once, each to die within `last` seconds.
    fn wave(&mut self, wave: usize, n: u32, last: f64) {
        for k in 0..n {
            let kind = &KINDS[(wave * 2 + usize::try_from(k % 2).expect("0 or 1")) % KINDS.len()];
            let turn = self.rolls.between(0.0, std::f32::consts::TAU);
            let d = 11.0 * self.spread * self.rolls.unit().sqrt();
            let home = (
                self.middle.0 + d * cosf(turn),
                self.middle.1 + d * sinf(turn),
            );
            self.spawned += 1;
            let id = ObjectId(MONSTERS + 0x1000 + self.spawned);
            let mut look = monster(kind);
            look.physicsdesc.position = Some(place(&self.app, home.0, home.1, 0.0, turn));
            self.create(id, look.clone());
            if kind.armed {
                self.arm(id, ObjectId(WEAPONS + self.spawned), "Kotiae");
            }
            self.bodies.push(Body {
                id,
                monster: true,
                home,
                turn,
                stamp: 1,
                next_place: self.now + f64::from(self.rolls.unit()),
                next_motion: self.now + f64::from(self.rolls.unit()),
                running: false,
            });
            let at = self.now + last * f64::from(self.rolls.between(0.3, 1.0));
            self.doomed.push(Doomed {
                id,
                look,
                at,
                fallen: false,
            });
        }
    }

    /// The waves' monsters whose time has come fall, and the fallen leave a corpse.
    fn deaths(&mut self) {
        let now = self.now;
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.doomed)
            .into_iter()
            .partition(|d| d.at <= now);
        self.doomed = rest;
        let dead = || m::InterpretedMotionState {
            current_style: Some(HAND_COMBAT),
            forward_command: Some(DEAD),
            ..Default::default()
        };
        for mut d in due {
            if !d.fallen {
                let k = self.bodies.iter().position(|b| b.id == d.id).expect("it");
                let b = self.bodies.swap_remove(k);
                self.motion(d.id, b.stamp + 1, HAND_COMBAT, dead());
                let place = self.app.world_state().and_then(|w| w.objects.get(&d.id));
                if let Some(o) = place.and_then(|o| o.sim.position.as_ref()) {
                    let to = d.look.physicsdesc.position.as_mut().expect("a place");
                    to.objcell_id = o.cell.0;
                    to.frame.origin = o.frame.origin.into();
                }
                d.at = now + FALL;
                d.fallen = true;
                self.doomed.push(d);
                continue;
            }
            let k = d.id.0 - MONSTERS - 0x1000;
            for id in [d.id, ObjectId(WEAPONS + k)] {
                self.send(
                    10,
                    &ItemDeleteObject {
                        id,
                        instance_sequence: 1,
                    },
                );
            }
            let id = ObjectId(CORPSES + k);
            self.spent.push(Bolt {
                id,
                by: None,
                hits: now + LIES,
            });
            d.look.wdesc.name = format!("Corpse of {}", d.look.wdesc.name);
            d.look.wdesc.obj_type = 0x200;
            d.look.physicsdesc.state = 0x414;
            self.create(id, d.look);
            self.motion(id, 1, HAND_COMBAT, dead());
        }
    }

    /// The server says `id` stands at `x`, `y`.
    fn stand(&mut self, id: ObjectId, x: f32, y: f32, stamp: u16) {
        let z = ground(&self.app, x, y);
        let (objcell_id, x, y) = cell(x, y);
        let origin = Vec3::new(x, y, z);
        self.send(
            10,
            &m::MovementPositionEvent {
                id,
                position: m::PositionPack {
                    flags: m::position_flags::IS_GROUNDED,
                    origin: Origin {
                        objcell_id,
                        origin: origin.into(),
                    },
                    orientation: facing(0.0),
                    instance_timestamp: 1,
                    position_timestamp: stamp,
                    ..Default::default()
                },
            },
        );
    }

    /// Combat lines at the event's rate, about 400 a minute, and more for a bigger crowd.
    fn chat(&mut self) {
        while self.next_chat <= self.now {
            self.next_chat += 0.15 / f64::from(self.spread * self.spread);
            let n = self.rolls.below(900);
            self.send(
                9,
                &pyreal_protocol::comms::CommunicationTextboxString {
                    text: format!("You scorch Fire Elemental for {n} points with Flame Bolt VI."),
                    text_type: 0x07,
                },
            );
        }
    }

    /// The server's part of one frame, then the client's.
    fn step(&mut self) -> Row {
        self.now += HEADLESS_STEP;
        if !self.bodies.is_empty() {
            self.moves();
            self.chat();
        }
        self.deaths();
        self.spells();
        let began = std::time::Instant::now();
        assert!(self.app.frame());
        #[allow(clippy::cast_possible_truncation)]
        let whole = (began.elapsed().as_secs_f64() * 1000.0) as f32;
        let physics = &self.app.objects().physics;
        let lost = self.flying.iter().filter(|b| physics.is_lost(b.id));
        self.blocked.extend(lost.filter_map(|b| b.by));
        let work = self
            .app
            .renderer()
            .present_costs()
            .and_then(|c| c.work)
            .unwrap_or_default();
        let r = std::ops::DerefMut::deref_mut(self.app.renderer_mut());
        let passes = r.engine.renderer.collect_timings(&r.gpu, false);
        #[allow(clippy::cast_possible_truncation)]
        let passes = passes.iter().map(|p| (p.name, p.ms as f32)).collect();
        Row {
            passes,
            work,
            cpu: whole - work.gpu_wait_ms,
            steps: self.app.step_seconds().map(|s| s * 1000.0),
            wait: work.gpu_wait_ms,
            sync: work.sync_ms,
            render: work.render_ms,
            upload: work.upload_ms,
        }
    }

    fn frames(&mut self, n: usize) -> Vec<Row> {
        (0..n).map(|_| self.step()).collect()
    }
}

/// A frame's times, ms: the processor's whole, each step's, and the drawing's parts.
struct Row {
    /// Each pass on the graphics device.
    passes: Vec<(&'static str, f32)>,
    work: PresentWork,
    cpu: f32,
    steps: [f32; STEP_COLUMNS.len()],
    wait: f32,
    sync: f32,
    render: f32,
    upload: f32,
}

fn report(name: &str, event: &Event, rows: &[Row]) {
    let line = |what: &str, of: &dyn Fn(&Row) -> f32| {
        let mut v: Vec<f32> = rows.iter().map(of).collect();
        v.sort_by(f32::total_cmp);
        let (mid, high, most) = (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]);
        if most >= 0.1 {
            println!("{name},{what},{mid:.2},{high:.2},{most:.2}");
        }
    };
    let bridge = event.app.renderer().bridge.as_ref();
    println!(
        "{name}: {} spells in the air, {} just spent, {} objects drawn",
        event.flying.len(),
        event.spent.len(),
        bridge.map_or(0, |b| b.counts.objects)
    );
    let s = event.app.objects().physics.stats;
    println!(
        "{name}: placed {}, not placed {} times, {} with no place now",
        s.moved,
        s.unplaced,
        event
            .flying
            .iter()
            .chain(&event.spent)
            .filter(|b| event.app.objects().physics.is_lost(b.id))
            .count()
    );
    let r = &event.app.renderer().engine.renderer;
    println!(
        "{name}: draws: {} particles in {}, {} translucent, objects {:?}",
        r.particles_drawn, r.particle_draws, r.sorted_draws, r.object_draws
    );
    println!("scene,what,median_ms,p95_ms,worst_ms");
    line("processor", &|r| r.cpu);
    for (k, step) in STEP_COLUMNS.iter().enumerate() {
        line(step, &|r| r.steps[k]);
    }
    line("draw: scene sync", &|r| r.sync);
    line("draw: render call", &|r| r.render);
    line("draw: uploads", &|r| r.upload);
    line("graphics wait", &|r| r.wait);
    let names: Vec<&str> = rows[0].passes.iter().map(|p| p.0).collect();
    for name in names {
        let of = |r: &Row| r.passes.iter().find(|p| p.0 == name).map_or(0.0, |p| p.1);
        line(&format!("pass {name}"), &of);
    }
}

/// The slowest frames of `rows` on the processor, with what each did.
fn worst(name: &str, rows: &[Row]) {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| rows[*b].cpu.total_cmp(&rows[*a].cpu));
    for k in order.into_iter().take(3) {
        let r = &rows[k];
        let mut steps: Vec<(&str, f32)> = STEP_COLUMNS.iter().copied().zip(r.steps).collect();
        steps.sort_by(|a, b| b.1.total_cmp(&a.1));
        let steps: Vec<String> = steps
            .iter()
            .take(4)
            .map(|(n, ms)| format!("{n} {ms:.1}"))
            .collect();
        let w = &r.work;
        println!(
            "{name}: frame {k} {:.1} ms ({}); sync {:.1} render {:.1} uploads {:.1} rays {:.1} \
             pipelines {:.1}; made {} pictures of {} KB, {} meshes, {} pipelines, {} ray meshes, \
             {} groups",
            r.cpu,
            steps.join(", "),
            w.sync_ms,
            w.render_ms,
            w.upload_ms,
            w.rays_ms,
            w.pipeline_ms,
            w.textures,
            w.texture_kb,
            w.meshes,
            w.pipelines,
            w.blas,
            w.bind_groups,
        );
    }
}

/// The renderer knows the setups of the objects held, for their lamps, and of no other.
fn setups_kept(event: &Event) {
    let held: std::collections::HashMap<_, _> = event
        .app
        .objects()
        .presences()
        .filter_map(|(id, p)| Some((id, p.setup_id?)))
        .collect();
    let bridge = event.app.renderer().bridge.as_ref().expect("a bridge");
    assert_eq!(bridge.setups, held);
}

/// The messages reach the world: the crowd stands where the server says, a spell flies, hits and
/// goes, and as many as asked for stay in the air.
#[test]
fn an_events_spells_fly_hit_and_go() {
    let _gpu = gpu_lock();
    let mut event = Event::new();
    event.crowd(4, 2);
    event.in_flight = 6;
    for _ in 0..60 {
        event.step();
    }
    let world = event.app.world_state().expect("a world");
    for b in &event.bodies {
        assert!(world.objects.contains_key(&b.id), "{:?} came", b.id);
    }
    assert_eq!(event.flying.len(), 6);
    let bolt = &event.flying[0];
    assert!(world.objects.contains_key(&bolt.id), "a spell came");
    assert!(!event.spent.is_empty(), "spells hit");
    let first = event.spent[0].id;
    for _ in 0..180 {
        event.step();
        setups_kept(&event);
    }
    let world = event.app.world_state().expect("a world");
    assert!(!world.objects.contains_key(&first), "a spent spell goes");
}

/// An object the client cannot place is tried again once a frame, however many messages the frame
/// brings, and stands as soon as the server says somewhere it can.
#[test]
fn a_crowds_messages_do_not_try_a_refused_object_again() {
    let _gpu = gpu_lock();
    let mut event = Event::new();
    let (refused, other) = (ObjectId(MONSTERS), ObjectId(MONSTERS + 1));
    let look = super::burst::dressed_bodies().swap_remove(0);
    let (x, y) = MIDDLE;
    let here = place(&event.app, x, y, 0.0, 0.0);
    let mut nowhere = here;
    nowhere.objcell_id = BLOCK << 16 | 0xFF00;
    for (id, at) in [(refused, nowhere), (other, here)] {
        let mut p = look.clone();
        p.physicsdesc.position = Some(at);
        event.create(id, p);
    }
    for _ in 0..5 {
        assert!(event.app.frame());
    }
    let physics = |e: &Event| {
        (
            e.app.objects().physics.stats.unplaced,
            e.app.objects().physics.is_lost(other),
        )
    };
    assert!(!physics(&event).1, "the other stands");
    let mut stamp = 0;
    let mut tries = |event: &mut Event, messages: u16| {
        for _ in 0..messages {
            stamp += 1;
            event.stand(other, x + 6.0 + f32::from(stamp) * 0.1, y, stamp);
        }
        let before = physics(event).0;
        assert!(event.app.frame());
        physics(event).0 - before
    };
    let quiet = tries(&mut event, 0);
    assert!(quiet > 0, "it is tried again");
    assert_eq!(tries(&mut event, 12), quiet, "and no more for the messages");
    event.stand(refused, x - 6.0, y, 1);
    assert!(event.app.frame());
    assert!(!event.app.objects().physics.is_lost(refused), "it stands");
}

/// The event's land, all of it come in.
fn arrived() -> Event {
    let mut event = Event::new();
    let start = std::time::Instant::now();
    while event
        .app
        .renderer()
        .bridge
        .as_ref()
        .is_some_and(|b| b.arriving())
        || event.app.renderer().loader.pictures_waiting() > 0
    {
        assert!(start.elapsed().as_secs() < 60, "the land comes in");
        event.step();
    }
    event
}

/// A wave's monsters come armed, fall and leave corpses.
#[test]
fn a_wave_comes_fights_and_leaves_corpses() {
    let _gpu = gpu_lock();
    let mut event = Event::new();
    event.wave(0, 4, 1.0);
    event.frames(5);
    let world = event.app.world_state().expect("a world");
    let has = |w: &pyreal_client_runtime::world_state::WorldState, base: u32| {
        (1..=4)
            .filter(|k| w.objects.contains_key(&ObjectId(base + k)))
            .count()
    };
    assert_eq!(has(world, MONSTERS + 0x1000), 4);
    assert_eq!(has(world, WEAPONS), 2, "the Tumeroks' weapons");
    for _ in 0..120 {
        event.frames(1);
        setups_kept(&event);
    }
    let world = event.app.world_state().expect("a world");
    assert_eq!(has(world, MONSTERS + 0x1000), 0);
    assert_eq!(has(world, WEAPONS), 0);
    assert_eq!(has(world, CORPSES), 4);
}

/// Waves of monsters coming at a defended place under fire, each of kinds not seen before: the
/// frames as a wave comes, the slowest of them, and the fight.
/// `PYREAL_WAVES` is "spells monsters players waves"; the rest as for the bench below.
#[test]
#[ignore = "a timing bench: run under the quiet machine lock"]
fn bench_waves_of_monsters_under_fire() {
    let _gpu = gpu_lock();
    let counts: Vec<u32> = std::env::var("PYREAL_WAVES")
        .unwrap_or_else(|_| "100 20 21 5".into())
        .split_whitespace()
        .map(|v| v.parse().expect("a count"))
        .collect();
    let out = std::env::var_os("PYREAL_EVENT_OUT").map(std::path::PathBuf::from);
    let mut event = arrived();
    event.crowd(0, counts[2]);
    event.in_flight = usize::try_from(counts[0]).expect("a count");
    event.frames(200);
    let (mut coming, mut fight) = (Vec::new(), Vec::new());
    for k in 0..usize::try_from(counts[3]).expect("a count") {
        event.wave(k, counts[1], 5.0);
        let rows = event.frames(45);
        worst(&format!("wave {k}"), &rows);
        coming.extend(rows);
        if let Some(dir) = &out {
            let path = dir.join(format!("wave{k}.png"));
            let r = event.app.renderer_mut();
            r.capture_png(&path).expect("a picture");
        }
        fight.extend(event.frames(105));
    }
    report("coming", &event, &coming);
    report("fight", &event, &fight);
    worst("fight", &fight);
}

/// The event's frames step by step: its empty land, its crowd, then the crowd under fire.
/// `PYREAL_EVENT` is "spells monsters players", `PYREAL_EVENT_PREFS` a preferences file,
/// `PYREAL_EVENT_SIZE` the window, `PYREAL_BASE_PACK` the pack and `PYREAL_EVENT_OUT` a folder for
/// a picture of each.
#[test]
#[ignore = "a timing bench: run under the quiet machine lock"]
fn bench_a_hundred_spells_over_a_crowd() {
    let _gpu = gpu_lock();
    let counts: Vec<u32> = std::env::var("PYREAL_EVENT")
        .unwrap_or_else(|_| "100 40 21".into())
        .split_whitespace()
        .map(|v| v.parse().expect("a count"))
        .collect();
    let out = std::env::var_os("PYREAL_EVENT_OUT").map(std::path::PathBuf::from);
    let picture = |event: &mut Event, name: &str| {
        if let Some(dir) = &out {
            let path = dir.join(format!("{name}.png"));
            event
                .app
                .renderer_mut()
                .capture_png(&path)
                .expect("a picture");
        }
    };
    let mut event = arrived();
    event.frames(60);
    let rows = event.frames(90);
    report("land", &event, &rows);
    picture(&mut event, "land");
    event.crowd(counts[1], counts[2]);
    event.frames(120);
    let rows = event.frames(120);
    report("crowd", &event, &rows);
    picture(&mut event, "crowd");
    event.in_flight = usize::try_from(counts[0]).expect("a count");
    // Until as many spent spells wait to go as will.
    event.frames(200);
    let rows = event.frames(240);
    report("spells", &event, &rows);
    picture(&mut event, "spells");
}

/// An event of any size on a preset of the player's choosing: monsters coming, falling and leaving
/// corpses without a pause among players under fire. `PYREAL_EVENT` is "spells monsters players",
/// `PYREAL_EVENT_PRESET` a quality preset's name and `PYREAL_EVENT_FRAMES` how many frames to time;
/// the rest as for the bench above.
#[test]
#[ignore = "a timing bench: run under the quiet machine lock"]
fn bench_a_huge_event() {
    let _gpu = gpu_lock();
    let counts: Vec<u32> = std::env::var("PYREAL_EVENT")
        .unwrap_or_else(|_| "400 160 84".into())
        .split_whitespace()
        .map(|v| v.parse().expect("a count"))
        .collect();
    let timed: usize =
        std::env::var("PYREAL_EVENT_FRAMES").map_or(240, |v| v.parse().expect("a count of frames"));
    let mut event = arrived();
    let read = pyreal_client_contract::options::store::inq_value;
    let preset = pyreal_client_contract::options::fidelity::preset_in_use(read);
    println!("preset: {}", preset.map_or("Custom", |p| p.name()));
    event.gather(counts[1], counts[2]);
    // A quarter of the monsters every 75 frames, each living as long as keeps their number.
    let mut wave = 0;
    let mut fight = |event: &mut Event, frames: usize| {
        let mut rows = Vec::new();
        for _ in 0..frames {
            if wave % 75 == 0 {
                event.wave(wave / 75, counts[1].div_ceil(4), 15.4);
            }
            wave += 1;
            rows.push(event.step());
        }
        rows
    };
    fight(&mut event, 150);
    event.in_flight = usize::try_from(counts[0]).expect("a count");
    fight(&mut event, 450);
    println!("the fight begins");
    let rows = fight(&mut event, timed);
    report("huge", &event, &rows);
    worst("huge", &rows);
    println!("huge: {} players' spells blocked", event.blocked.len());
    if let Some(dir) = std::env::var_os("PYREAL_EVENT_OUT") {
        let path = std::path::Path::new(&dir).join("huge.png");
        let r = event.app.renderer_mut();
        r.capture_png(&path).expect("a picture");
    }
}
