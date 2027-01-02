//! Objects ease into view when they come while the character plays, and not when they come with
//! the land at log-in; a missile the server deletes in flight goes as a ghost, and one that hit
//! does not; a spell piece hidden by an impact with no effect of its own dissolves out. Fixture: the
//! retail dats and a graphics device.

use std::time::{Duration, Instant};

use pyreal_client::app::App;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::scene::SceneConfig;
use pyreal_engine::appear::{Show, ARRIVAL_QUIET, VANISH_SECONDS};
use pyreal_primitives::{LocalTime, ObjectId, Quat, Vec3};
use pyreal_protocol::objects::{
    InventoryPickupEvent, ItemCreateObject, ItemDeleteObject, ItemParentEvent, ItemSetState,
    ObjectCreatePayload,
};
use pyreal_protocol::types::physicsdesc::{flags, PhysicsEventStamp};
use pyreal_protocol::Message;

use crate::common::gpu_lock;

/// The academy door's setup, Flame Bolt's and its script table (with its Explode), and Bed of
/// Blades' piece (a whirling blade the server sends with no script table).
const DOOR: u32 = 0x0200_05DA;
const BOLT: u32 = 0x0200_040D;
const BOLT_SCRIPTS: u32 = 0x3400_0005;
const BLADE: u32 = 0x0200_03FC;
/// A human body, which has hands to hold with.
const HUMAN: u32 = 0x0200_0001;
/// `PhysicsState`'s missile, no-draw and ethereal bits.
const MISSILE: u32 = 0x40;
const NODRAW: u32 = 0x20;
const ETHEREAL: u32 = 0x4;

fn app() -> App {
    let mut app = App::new(Config {
        headless: true,
        width: 320,
        height: 240,
        sound: false,
        ui: false,
        dat_dir: pyreal_dat::testing::dat_dir(),
        ..Default::default()
    })
    .expect("a headless App over the retail dats");
    app.load_static_scene(SceneConfig {
        character: true,
        land_radius: 1,
        scenery_radius: 0,
        ..Default::default()
    })
    .expect("real terrain and a body");
    app
}

/// Server object `id` of `setup` with state word `state` and script table `scripts`, `ahead`
/// metres in front of the camera.
pub(super) fn create(
    app: &mut App,
    id: ObjectId,
    setup: u32,
    scripts: Option<u32>,
    state: u32,
    ahead: f32,
) {
    let (block, camera) = {
        let w = app.world_state().expect("a world");
        (
            w.viewer_block().expect("the viewer block"),
            w.camera.frame(),
        )
    };
    let mut p = ObjectCreatePayload {
        id,
        ..Default::default()
    };
    p.physicsdesc.bitfield |= flags::SETUP | flags::POSITION;
    p.physicsdesc.setup_id = Some(setup);
    if scripts.is_some() {
        p.physicsdesc.bitfield |= flags::PETABLE;
        p.physicsdesc.phstable_id = scripts;
    }
    p.physicsdesc.state = state;
    p.physicsdesc.position = Some(pyreal_protocol::types::PositionWire {
        objcell_id: (u32::try_from(block.0).expect("a block") << 24)
            | (u32::try_from(block.1).expect("a block") << 16)
            | 1,
        frame: pyreal_protocol::types::Frame {
            origin: pyreal_physics::math::localtoglobal(&camera, Vec3::new(0.0, ahead, -1.0))
                .into(),
            orientation: Quat::IDENTITY.into(),
        },
    });
    p.physicsdesc.timestamps.instance = 1;
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemCreateObject::OPCODE,
            body: pyreal_protocol::write_body(&ItemCreateObject(p)).expect("a create"),
        },
        LocalTime(1.0),
    );
}

/// The server's state word `state` for `id`.
fn set_state(app: &mut App, id: ObjectId, state: u32, at: f64) {
    let timestamps = pyreal_protocol::types::physicsdesc::PhysicsEventStamp {
        instance: 1,
        event: 1,
    };
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemSetState::OPCODE,
            body: pyreal_protocol::write_body(&ItemSetState {
                state,
                id,
                timestamps,
            })
            .expect("a state"),
        },
        LocalTime(at),
    );
}

/// The server's delete of `id`.
pub(super) fn delete(app: &mut App, id: ObjectId, at: f64) {
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: ItemDeleteObject::OPCODE,
            body: pyreal_protocol::write_body(&ItemDeleteObject {
                id,
                instance_sequence: 1,
            })
            .expect("a delete"),
        },
        LocalTime(at),
    );
}

/// Message `m` from the server.
fn send<M: Message>(app: &mut App, m: &M, at: f64) {
    app.probe_mut().objects_mut().apply_event(
        &SessionEvent::WorldObject {
            opcode: M::OPCODE,
            body: pyreal_protocol::write_body(m).expect("the message encodes"),
        },
        LocalTime(at),
    );
}

fn ghosts(app: &App) -> usize {
    app.renderer().bridge.as_ref().map_or(0, |b| b.ghosts())
}

fn showing(app: &App, id: ObjectId) -> Option<Show> {
    app.renderer().bridge.as_ref()?.showing(id)
}

/// Frames until `done` says so, at most `most`; whether it did.
pub(super) fn frames_until(
    app: &mut App,
    most: Duration,
    mut done: impl FnMut(&App) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < most {
        assert!(app.frame());
        if done(app) {
            return true;
        }
    }
    false
}

#[test]
fn what_comes_with_the_land_shows_at_once_and_what_comes_later_eases_in() {
    let _gpu = gpu_lock();
    let mut app = app();
    for _ in 0..4 {
        assert!(app.frame());
    }
    // A create with the log-in's land: drawn whole from its first frame.
    let early = ObjectId(0x7000_0050);
    create(&mut app, early, DOOR, None, 0, 8.0);
    assert!(app.frame());
    assert_eq!(
        showing(&app, early),
        Some(Show::Whole),
        "log-in objects do not ease in"
    );

    // Past the quiet after the land loaded, a create eases in, and is whole in its time.
    let quiet = Duration::from_secs_f64(ARRIVAL_QUIET + 0.3);
    let _ = frames_until(&mut app, quiet, |_| false);
    let later = ObjectId(0x7000_0051);
    // Its first step is as long as the frame before it, so the time runs from there.
    let start = Instant::now();
    assert!(app.frame());
    create(&mut app, later, DOOR, None, 0, 6.0);
    assert!(app.frame());
    let first = showing(&app, later);
    assert!(
        matches!(first, Some(Show::Coming { .. })),
        "a create while playing eases in: {first:?}"
    );
    assert!(first.is_some_and(|s| s.left_out() > 0.3), "{first:?}");
    assert!(
        frames_until(&mut app, Duration::from_secs(3), |a| {
            showing(a, later) == Some(Show::Whole)
        }),
        "whole in its time"
    );
    // The bridge's clock is the frames' own, each step at most a quarter second.
    assert!(
        start.elapsed() >= Duration::from_millis(300),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(showing(&app, early), Some(Show::Whole));
}

/// A spell that missed is deleted in flight: it goes as a ghost.
#[test]
fn a_missile_deleted_in_flight_goes_as_a_ghost() {
    let _gpu = gpu_lock();
    let mut app = app();
    for _ in 0..4 {
        assert!(app.frame());
    }
    let bolt = ObjectId(0x7000_0060);
    create(&mut app, bolt, BOLT, Some(BOLT_SCRIPTS), MISSILE, 6.0);
    assert!(app.frame());
    assert!(showing(&app, bolt).is_some(), "the bolt is drawn");
    delete(&mut app, bolt, 2.0);
    assert!(app.frame());
    let bridge = app.renderer().bridge.as_ref().expect("a bridge");
    assert_eq!(bridge.showing(bolt), None, "the world let it go");
    assert_eq!(bridge.number_of(bolt), None, "nothing can pick it");
    assert_eq!(bridge.ghosts(), 1, "drawn on as a ghost");
    let most = Duration::from_secs_f32(VANISH_SECONDS + 2.0);
    assert!(
        frames_until(&mut app, most, |a| a
            .renderer()
            .bridge
            .as_ref()
            .is_some_and(|b| b.ghosts() == 0)),
        "the ghost goes once its model has dissolved"
    );
}

/// A missile in a hand is not in flight: picked up out of it, it leaves no ghost, and the effects
/// on it are not let go, since the same object comes back to the hand.
#[test]
fn a_missile_picked_up_out_of_a_hand_leaves_no_ghost() {
    let _gpu = gpu_lock();
    let mut app = app();
    for _ in 0..4 {
        assert!(app.frame());
    }
    let (holder, held) = (ObjectId(0x7000_0063), ObjectId(0x7000_0064));
    create(&mut app, holder, HUMAN, None, 0, 6.0);
    create(&mut app, held, BOLT, Some(BOLT_SCRIPTS), MISSILE, 6.0);
    let stamp = |event| PhysicsEventStamp { instance: 1, event };
    send(
        &mut app,
        &ItemParentEvent {
            creature: holder,
            item: held,
            location: 1,
            placement_frame: 1,
            timestamps: stamp(1),
        },
        2.0,
    );
    assert!(app.frame());
    assert!(showing(&app, held).is_some(), "drawn in the hand");
    send(
        &mut app,
        &InventoryPickupEvent {
            id: held,
            timestamps: stamp(2),
        },
        3.0,
    );
    assert!(app.frame());
    assert_eq!(showing(&app, held), None, "out of the hand");
    assert_eq!(ghosts(&app), 0);
}

/// A spell that hits is hidden by its impact (the server's state word with no-draw, beside its
/// Explode script, which its script table has) before its delete, and ends as it did: no ghost.
#[test]
fn a_missile_that_hit_goes_at_its_delete() {
    let _gpu = gpu_lock();
    let mut app = app();
    for _ in 0..4 {
        assert!(app.frame());
    }
    let bolt = ObjectId(0x7000_0061);
    create(&mut app, bolt, BOLT, Some(BOLT_SCRIPTS), MISSILE, 6.0);
    assert!(app.frame());
    set_state(&mut app, bolt, MISSILE | NODRAW | ETHEREAL, 2.0);
    assert!(app.frame());
    assert_eq!(
        ghosts(&app),
        0,
        "its Explode stands for its going: no dissolve"
    );
    delete(&mut app, bolt, 3.0);
    assert!(app.frame());
    let bridge = app.renderer().bridge.as_ref().expect("a bridge");
    assert_eq!(bridge.showing(bolt), None, "the world let it go");
    assert_eq!(bridge.ghosts(), 0, "a missile that hit leaves no ghost");
}

/// A spell piece whose impact has no effect of its own (Bed of Blades' blade, which the server
/// sends with no script table) is hidden by its impact's state word: its model dissolves out
/// where it was, nothing picks it, and its delete five seconds later leaves nothing behind.
#[test]
fn a_spell_piece_hidden_with_no_impact_of_its_own_dissolves() {
    let _gpu = gpu_lock();
    let mut app = app();
    for _ in 0..4 {
        assert!(app.frame());
    }
    let blade = ObjectId(0x7000_0062);
    create(&mut app, blade, BLADE, None, MISSILE, 6.0);
    assert!(app.frame());
    let number = app
        .renderer()
        .bridge
        .as_ref()
        .and_then(|b| b.number_of(blade))
        .expect("the blade is drawn");
    set_state(&mut app, blade, MISSILE | NODRAW | ETHEREAL, 2.0);
    assert!(app.frame());
    let bridge = app.renderer().bridge.as_ref().expect("a bridge");
    assert_eq!(bridge.ghosts(), 1, "its model dissolves as a ghost");
    assert!(
        bridge.showing(blade).is_some(),
        "the hidden piece is still in the world"
    );
    assert_ne!(
        bridge.number_of(blade),
        Some(number),
        "nothing picks what dissolves"
    );
    let most = Duration::from_secs_f32(VANISH_SECONDS + 2.0);
    assert!(
        frames_until(&mut app, most, |a| ghosts(a) == 0),
        "the model is gone once dissolved"
    );
    delete(&mut app, blade, 7.0);
    assert!(
        frames_until(&mut app, most, |a| ghosts(a) == 0
            && a.renderer()
                .bridge
                .as_ref()
                .is_some_and(|b| b.showing(blade).is_none())),
        "its delete leaves nothing behind"
    );
}
