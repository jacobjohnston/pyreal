//! With Landscape Smoothing on, what a body holds is drawn moved with the body: by the shore, where
//! retail's physics sinks a body into its water and the body is drawn up on the ground, its staff
//! comes up with it, for the player, a creature, one drawn tall, and a thing held by a held thing.
//! Fixture: the retail dats and a graphics device.

use glam::Vec3A;
use pyreal_client::app::App;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::render_prefs::{FidelityPreferences, RenderPreferences};
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_primitives::{CellId, Frame, LocalTime, ObjectId, Position, Quat, Vec3};
use pyreal_protocol::objects::{ItemCreateObject, ObjectCreatePayload};
use pyreal_protocol::types::physicsdesc::flags;
use pyreal_protocol::types::{Frame as WireFrame, PositionWire};
use pyreal_protocol::Message;

use crate::common::gpu_lock;

pub(super) const PLAYER: ObjectId = ObjectId(0x5000_0001);
const PLAYERS_STAFF: ObjectId = ObjectId(0x8000_0001);
pub(super) const CREATURE: ObjectId = ObjectId(0x7000_0002);
const CREATURES_STAFF: ObjectId = ObjectId(0x8000_0002);
const GIANT: ObjectId = ObjectId(0x7000_0003);
const GIANTS_STAFF: ObjectId = ObjectId(0x8000_0003);
/// A body in the creature's other hand, holding a staff in turn.
const RIDER: ObjectId = ObjectId(0x8000_0004);
const RIDERS_STAFF: ObjectId = ObjectId(0x8000_0005);
/// The Aluvian man's setup and motion table, and retail's plain staff.
const MAN: u32 = 0x0200_0001;
const MAN_MOTIONS: u32 = 0x0900_0001;
const STAFF: u32 = 0x0200_024E;
const RIGHT_HAND: u32 = 1;
const LEFT_HAND: u32 = 2;
/// Low ground by the water in block 0xD998: retail's physics sinks a body 0.45 m into it.
pub(super) const CELL: CellId = CellId(0xD998_003A);
pub(super) const SHORE: Vec3 = Vec3::new(177.938_39, 38.898_228, -0.445);

fn create(app: &mut App, p: ObjectCreatePayload) {
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemCreateObject::OPCODE,
            body: pyreal_protocol::write_body(&ItemCreateObject(p)).expect("a create"),
        },
        LocalTime(1.0),
    );
}

/// A man standing at `at` in [`CELL`], `scale` times his size.
pub(super) fn body(app: &mut App, id: ObjectId, scale: f32, at: Vec3) {
    let mut p = ObjectCreatePayload {
        id,
        ..Default::default()
    };
    p.physicsdesc.bitfield |= flags::SETUP | flags::POSITION | flags::MTABLE | flags::OBJSCALE;
    p.physicsdesc.setup_id = Some(MAN);
    p.physicsdesc.mtable_id = Some(MAN_MOTIONS);
    p.physicsdesc.object_scale = Some(scale);
    // Ethereal, so the three stand in one place.
    p.physicsdesc.state = 0x4;
    p.physicsdesc.position = Some(PositionWire {
        objcell_id: CELL.0,
        frame: WireFrame {
            origin: at.into(),
            orientation: Quat::IDENTITY.into(),
        },
    });
    create(app, p);
}

/// `id` of `setup`, held by `holder` at `location`.
fn held(app: &mut App, id: ObjectId, setup: u32, holder: ObjectId, location: u32) {
    let mut p = ObjectCreatePayload {
        id,
        ..Default::default()
    };
    p.physicsdesc.bitfield |= flags::SETUP | flags::PARENT | flags::ANIMFRAME;
    p.physicsdesc.setup_id = Some(setup);
    p.physicsdesc.parent = Some((holder, location));
    p.physicsdesc.animframe_id = Some(1);
    create(app, p);
}

/// How far `id` is drawn above where the world has it: its first drawn part's instance over that
/// part's frame.
pub(super) fn lift(app: &App, id: ObjectId) -> f32 {
    let ws = app.world_state().expect("a world");
    let bridge = app.renderer().bridge.as_ref().expect("a bridge");
    let number = bridge
        .number_of(id)
        .unwrap_or_else(|| panic!("{:#010X} is drawn", id.0));
    let parts: Vec<Frame> = match ws.character.as_ref().filter(|_| id == PLAYER) {
        Some(c) => c.driver().part_array.parts.iter().map(|p| p.pos).collect(),
        None => ws.server_object_part_frames(id).expect("its parts"),
    };
    let offset = bridge.offset();
    let at = |f: &Frame| Vec3A::new(f.origin.x, f.origin.y, f.origin.z) + Vec3A::from(offset);
    app.renderer()
        .engine
        .scene
        .instances()
        .filter(|(_, i)| i.object == number)
        .find_map(|(_, i)| {
            let t = i.transform.translation;
            // Its own part: the one straight under or over it.
            parts
                .iter()
                .map(|f| t - at(f))
                .filter(|d| d.truncate().length() < 1e-3 && d.z.abs() < 2.0)
                .map(|d| d.z)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        })
        .expect("a drawn part over its frame")
}

/// The shore's land with Landscape Smoothing on, drawn `width` by `height`, and the player's
/// object.
pub(super) fn shore(width: u32, height: u32) -> App {
    let mut app = App::new(Config {
        headless: true,
        width,
        height,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    let render = RenderPreferences {
        fidelity: FidelityPreferences::parse_switch("LandscapeSmoothing=high").expect("a setting"),
        ..Default::default()
    };
    app.load_static_scene(SceneConfig {
        landblock: 0xD998,
        render,
        character: true,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain and a body");
    app.probe_mut()
        .objects_mut()
        .apply_event(&SessionEvent::PlayerCreated(PLAYER), LocalTime(1.0));
    body(&mut app, PLAYER, 1.0, SHORE);
    app
}

/// Puts the player at `at` in [`CELL`], facing north, and draws until the land is in.
pub(super) fn stand(app: &mut App, at: Vec3) {
    app.probe_mut()
        .world_state_mut()
        .expect("a world")
        .character
        .as_mut()
        .expect("a body")
        .teleport(Position {
            cell: CELL,
            frame: Frame::new(at, Quat::IDENTITY),
        });
    for _ in 0..30 {
        assert!(app.frame());
    }
    let land = app.renderer().engine.land.as_ref().expect("the land");
    assert!(!land.drawn.is_empty(), "Landscape Smoothing is on");
}

#[test]
fn a_held_staff_is_drawn_up_on_the_shore_with_the_body_that_holds_it() {
    let _gpu = gpu_lock();
    let mut app = shore(320, 240);
    body(&mut app, CREATURE, 1.0, SHORE);
    body(&mut app, GIANT, 5.0, SHORE);
    held(&mut app, PLAYERS_STAFF, STAFF, PLAYER, RIGHT_HAND);
    held(&mut app, CREATURES_STAFF, STAFF, CREATURE, RIGHT_HAND);
    held(&mut app, GIANTS_STAFF, STAFF, GIANT, RIGHT_HAND);
    held(&mut app, RIDER, MAN, CREATURE, LEFT_HAND);
    held(&mut app, RIDERS_STAFF, STAFF, RIDER, RIGHT_HAND);
    stand(&mut app, SHORE);

    let pairs = [
        ("the player", PLAYER, PLAYERS_STAFF),
        ("a creature", CREATURE, CREATURES_STAFF),
        ("a tall creature", GIANT, GIANTS_STAFF),
        ("a held body", CREATURE, RIDER),
        ("a held body's own", CREATURE, RIDERS_STAFF),
    ];
    let lifts = pairs.map(|(name, holder, item)| (name, lift(&app, holder), lift(&app, item)));
    for (name, holder, item) in lifts {
        eprintln!("{name}: the body is drawn {holder:.3} m up, what it holds {item:.3} m");
    }
    for (name, holder, item) in lifts {
        assert!(holder > 0.3, "{name}: the body is drawn up on the ground");
        assert!(
            (holder - item).abs() < 1e-3,
            "{name}: the body is drawn {holder} m up and what it holds {item} m"
        );
    }
}
