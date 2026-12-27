//! A teleport to another place and back as the frame takes it, with the server's objects about:
//! the server's `Effects_PlayerTeleport` (`0xF751`) and then its `Movement_PositionEvent`
//! (`0xF748`) with a newer teleport stamp, handled in the frame's object step, and the window
//! round the destination built over the frames after, or kept waiting as a slow device keeps it.
//! Fixture: the retail dats' Holtburg (landblock 0xA9B4), a body built with no device.

use pyreal_client_contract::teleport::TeleportAnimState;
use pyreal_client_net::client_session::SessionEvent;
use pyreal_primitives::{CellId, LocalTime, ObjectId, Vec3};
use pyreal_protocol::movement::{MovementPositionEvent, PositionPack};
use pyreal_protocol::objects::{ItemCreateObject, ObjectCreatePayload};
use pyreal_protocol::types::{physicsdesc, Origin, PositionWire};
use pyreal_protocol::Opcode;

use super::*;
use crate::sim_present::SimPresentation;

pub(super) const PLAYER: ObjectId = ObjectId(0x5000_0F30);
/// Where the player stands before the portal: a land cell of Holtburg.
pub(super) const HOME: u32 = 0xA9B4_0021;
/// Where the portal puts him: a land cell of a block well outside Holtburg's window.
const AWAY: u32 = 0xC6A9_0001;

/// The physics script table the server gives a human body, which holds its hide and unhide
/// scripts.
const HUMAN_SCRIPTS: u32 = 0x3400_0004;

/// `Item_CreateObject 0xF745` for the player at `cell`, with the human body's script table.
fn create_player_at(cell: u32, origin: Vec3) -> SessionEvent {
    create_with_scripts_at(PLAYER, 0x0200_0001, 0, cell, origin, Some(HUMAN_SCRIPTS))
}

/// `Item_CreateObject 0xF745` for `id` at `cell`, of setup `setup` and physics state `state`.
pub(super) fn create_at(
    id: ObjectId,
    setup: u32,
    state: u32,
    cell: u32,
    origin: Vec3,
) -> SessionEvent {
    create_with_scripts_at(id, setup, state, cell, origin, None)
}

/// [`create_at`], with the physics script table `scripts` when one is named.
fn create_with_scripts_at(
    id: ObjectId,
    setup: u32,
    state: u32,
    cell: u32,
    origin: Vec3,
    scripts: Option<u32>,
) -> SessionEvent {
    let mut p = ObjectCreatePayload {
        id,
        ..ObjectCreatePayload::default()
    };
    p.physicsdesc.bitfield |= physicsdesc::flags::SETUP | physicsdesc::flags::POSITION;
    if let Some(table) = scripts {
        p.physicsdesc.bitfield |= physicsdesc::flags::PETABLE;
        p.physicsdesc.phstable_id = Some(table);
    }
    p.physicsdesc.setup_id = Some(setup);
    p.physicsdesc.state = state;
    p.physicsdesc.position = Some(PositionWire {
        objcell_id: cell,
        frame: pyreal_protocol::types::Frame {
            origin: pyreal_protocol::types::Vec3 {
                x: origin.x,
                y: origin.y,
                z: origin.z,
            },
            orientation: pyreal_protocol::types::Quat::default(),
        },
    });
    p.physicsdesc.timestamps.instance = 1;
    let body = pyreal_protocol::write_blob(&ItemCreateObject(p)).expect("the create encodes");
    SessionEvent::WorldObject {
        opcode: Opcode::ITEM_CREATE_OBJECT,
        body: body[4..].to_vec(),
    }
}

/// `Effects_PlayerTeleport 0xF751`: a teleport is coming. It carries a sequence and nothing else.
pub(super) fn teleport_coming() -> SessionEvent {
    SessionEvent::WorldObject {
        opcode: Opcode::EFFECTS_PLAYER_TELEPORT,
        body: vec![1, 0],
    }
}

/// `Movement_PositionEvent 0xF748` about the player with its teleport stamp advanced: the move.
pub(super) fn teleport_to(cell: u32, origin: Vec3, teleport_ts: u16) -> SessionEvent {
    let m = MovementPositionEvent {
        id: PLAYER,
        position: PositionPack {
            flags: 0,
            origin: Origin {
                objcell_id: cell,
                origin: pyreal_protocol::types::Vec3 {
                    x: origin.x,
                    y: origin.y,
                    z: origin.z,
                },
            },
            orientation: pyreal_protocol::types::Quat::default(),
            velocity: None,
            placement_id: None,
            instance_timestamp: 1,
            position_timestamp: teleport_ts,
            teleport_timestamp: teleport_ts,
            force_position_timestamp: 0,
        },
    };
    let body = pyreal_protocol::write_blob(&m).expect("the position event encodes");
    SessionEvent::WorldObject {
        opcode: Opcode::MOVEMENT_POSITION_EVENT,
        body: body[4..].to_vec(),
    }
}

/// A body's physics state as the server hides it for a teleport: hidden, ignoring collisions,
/// with gravity.
const HIDDEN_WORD: u32 = 0x0000_4410;
/// The same body unhidden: reporting collisions, with gravity.
const SHOWN_WORD: u32 = 0x0000_0408;

/// `Item_SetState 0xF74B`: `id`'s whole physics state word, at state stamp `stamp`.
fn state_of(id: ObjectId, state: u32, stamp: u16) -> SessionEvent {
    let body = pyreal_protocol::write_blob(&pyreal_protocol::objects::ItemSetState {
        state,
        id,
        timestamps: pyreal_protocol::types::physicsdesc::PhysicsEventStamp {
            instance: 1,
            event: stamp,
        },
    })
    .expect("the state event encodes");
    SessionEvent::WorldObject {
        opcode: Opcode::ITEM_SET_STATE,
        body: body[4..].to_vec(),
    }
}

/// The script type a human body's table plays to hide it: its first hook makes the body fully
/// see-through at once.
const HIDE_SCRIPT: i32 = 118;

/// `Effects_PlayScriptType 0xF755`: play script type `script_type` on `id`, at full strength.
fn play_script_type(id: ObjectId, script_type: i32) -> SessionEvent {
    let body = pyreal_protocol::write_blob(&pyreal_protocol::objects::EffectsPlayScriptType {
        id,
        script_type,
        intensity: 1.0,
    })
    .expect("the script event encodes");
    SessionEvent::WorldObject {
        opcode: Opcode::EFFECTS_PLAY_SCRIPT_TYPE,
        body: body[4..].to_vec(),
    }
}

/// One message as the frame's object step hands it on: to the object tables, to the teleport
/// state (told when the player's position was accepted, and his states), then the player's own
/// teleport and movement tail.
pub(super) fn object_step(app: &mut App<NullShell>, shell: &mut NullShell, event: &SessionEvent) {
    let now = LocalTime(app.timer.cur_time);
    let accepted = app.objects.stats.player_positions_accepted;
    app.objects.apply_event(event, now);
    app.teleport.apply_events(std::slice::from_ref(event));
    if app.objects.stats.player_positions_accepted > accepted {
        app.teleport.player_position_accepted();
    }
    app.teleport_take_player_states();
    app.player_teleport_use_time(shell);
}

pub(super) fn sim_mut(app: &mut App<NullShell>) -> &mut SimPresentation {
    app.present
        .as_any_mut()
        .downcast_mut::<SimPresentation>()
        .expect("the sim presentation")
}

pub(super) fn logged_in() -> (App<NullShell>, NullShell) {
    let store = std::sync::Arc::new(pyreal_dat::testing::open_store().unwrap_or_else(|| {
        panic!(
            "the retail dats are this test's oracle and they are not under {}",
            pyreal_dat::testing::dat_dir().display()
        )
    }));
    logged_in_at(store, HOME, Vec3::new(96.0, 96.0, 0.0))
}

/// A settings folder of this run's own, so the hitch reports a slow debug frame writes stay out of
/// the source tree.
fn settings_folder() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "pyreal-teleport-arrival-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("a settings folder");
    dir
}

/// [`logged_in`] over `store`, in land cell `home` at `at`.
fn logged_in_at(
    store: std::sync::Arc<pyreal_dat::RetailDatStore>,
    home: u32,
    at: Vec3,
) -> (App<NullShell>, NullShell) {
    let mut app = App::<NullShell>::bring_up_with_store(
        Config {
            headless: true,
            frames: None,
            connect: false,
            sound: false,
            dat_dir: std::path::PathBuf::from("a directory that does not exist"),
            preferences_file: settings_folder().join("UserPreferences.ini"),
            ..Config::default()
        },
        Some(store),
        |_| {
            let mut p = Platform::headless(64, 64);
            p.clock = Box::new(crate::platform::clock::FixedStepClock::new(1.0 / 60.0));
            Ok(p)
        },
        |_, _, _, _| Ok(Box::new(SimPresentation::new(64, 64))),
    )
    .expect("bring-up");
    let mut shell = NullShell;
    app.start_shell(&mut shell).expect("the shell starts");
    app.load_static_scene(crate::scene::SceneConfig {
        landblock: u16::try_from(home >> 16).expect("a landblock"),
        character: true,
        ..crate::scene::SceneConfig::default()
    })
    .expect("the world loads");
    object_step(&mut app, &mut shell, &SessionEvent::PlayerCreated(PLAYER));
    object_step(&mut app, &mut shell, &create_player_at(home, at));
    let mut frames = 0;
    while !(app.teleport.anim.state == TeleportAnimState::Off
        && app.teleport.tunnels_played == 1
        && !app.teleport.world_hidden())
    {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 1200, "the login tunnel never ended");
    }
    (app, shell)
}

/// A portal, after a frame's teleport animation has run with no teleport coming: the server's
/// two messages arrive in that frame's object step, and the body is moved.
fn portal(app: &mut App<NullShell>, shell: &mut NullShell) {
    object_step(app, shell, &teleport_coming());
    object_step(
        app,
        shell,
        &teleport_to(AWAY, Vec3::new(12.0, 12.0, 300.0), 1),
    );
    let ws = app.world.as_ref().expect("a world");
    assert_eq!(
        ws.character.as_ref().expect("a body").position().cell,
        CellId(AWAY),
        "the teleport moved the body"
    );
    assert_eq!(
        ws.viewer_block(),
        Some((0xC6, 0xA9)),
        "the landscape was let go and its window stands at the destination"
    );
}

/// Frames until the portal tunnel has ended and the world is drawn again.
pub(super) fn through_the_tunnel(app: &mut App<NullShell>, shell: &mut NullShell) {
    let mut frames = 0;
    while !(app.teleport.anim.state == TeleportAnimState::Off && !app.teleport.world_hidden()) {
        assert!(app.frame(shell));
        frames += 1;
        assert!(frames < 1200, "the tunnel never ended");
    }
}

/// Behaviour: world.teleport.an-object-left-behind-waits-for-its-cells-while-they-load
///
/// **A portal left behind by a portal trip outlives its destruction deadline while the cells it
/// stands in are still loading on the way back, and stands in the world again once they are in.**
/// Logged in at Holtburg with a portal standing there, the player portals away and comes back
/// fifteen seconds later; the window round Holtburg is then kept loading for twenty seconds more,
/// past the 25 s the portal had from the moment the trip let it go. Object maintenance waits while
/// the cells load, so the portal is still held when they come in, and is put back where it stood.
/// Destroyed meanwhile, it would be gone for good: the server, which the player came back to inside
/// its own forget time, still counts it known and never sends it again.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn an_object_left_behind_outlives_its_deadline_while_its_cells_load_on_the_way_back() {
    const PORTAL: ObjectId = ObjectId(0x7000_0001);
    let (mut app, mut shell) = logged_in();
    let ground = |app: &App<NullShell>, cell: u32, x: f32, y: f32| {
        let land = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body")
            .land();
        land.ground_height(CellId(cell).landblock(), x, y)
            .expect("the ground")
            + 0.5
    };
    let standing = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let o = c.world.get(c.world.by_object_id(PORTAL)?)?;
        o.cell.map(|_| o.position.frame.origin)
    };
    let frames = |app: &mut App<NullShell>, shell: &mut NullShell, seconds: f64| {
        let until = app.timer.cur_time + seconds;
        while app.timer.cur_time < until {
            assert!(app.frame(shell));
        }
    };

    // A portal on the ground at Holtburg.
    let at = Vec3::new(60.0, 60.0, ground(&app, HOME, 60.0, 60.0));
    object_step(
        &mut app,
        &mut shell,
        &create_at(PORTAL, 0x0200_01B3, 0x0C0C, HOME, at),
    );
    frames(&mut app, &mut shell, 1.0);
    let stood = standing(&app).expect("the portal stands at Holtburg");

    // Away for fifteen seconds; the trip let the portal go at its first frame.
    portal(&mut app, &mut shell);
    through_the_tunnel(&mut app, &mut shell);
    frames(&mut app, &mut shell, 15.0);
    assert!(
        app.objects.presence(PORTAL).is_some(),
        "the client still holds the portal"
    );

    // Back, with Holtburg's cells loading for twenty seconds.
    sim_mut(&mut app).hold_streaming(true);
    object_step(&mut app, &mut shell, &teleport_coming());
    let home = Vec3::new(96.0, 96.0, ground(&app, HOME, 96.0, 96.0));
    object_step(&mut app, &mut shell, &teleport_to(HOME, home, 2));
    frames(&mut app, &mut shell, 20.0);
    assert!(
        app.objects.presence(PORTAL).is_some(),
        "the portal was destroyed while its cells were loading"
    );

    sim_mut(&mut app).hold_streaming(false);
    through_the_tunnel(&mut app, &mut shell);
    frames(&mut app, &mut shell, 1.0);
    assert_eq!(
        standing(&app),
        Some(stood),
        "the portal stands where it stood once its cells are in"
    );
}

/// Behaviour: world.teleport.nothing-moves-while-the-cells-round-the-player-load
///
/// **The physics step waits while the cells round the player are still loading after a portal
/// trip, and steps again once they are in.** The player portals to a block well away and the
/// cells there are kept loading for two seconds: no physics tick runs the whole time, so the body's
/// own clock stands still where it was put, while the portal tunnel plays on. Once they are in,
/// the ticks run again, the time spent waiting dropped rather than caught up in one step.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_physics_step_waits_while_the_cells_round_the_player_load_after_a_portal_trip() {
    let (mut app, mut shell) = logged_in();
    let ticks = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let body = c.world.get(c.handle).expect("the body");
        (c.stats.physics_ticks, body.update_time, body.position)
    };

    sim_mut(&mut app).hold_streaming(true);
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(AWAY, Vec3::new(12.0, 12.0, 300.0), 1),
    );
    let landed = ticks(&app);
    let until = app.timer.cur_time + 2.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
        assert_eq!(
            ticks(&app),
            landed,
            "physics stepped while the cells were loading"
        );
    }
    assert!(
        app.teleport.anim.state.is_tunnel(),
        "the portal tunnel plays on meanwhile: {:?}",
        app.teleport.anim.state
    );

    sim_mut(&mut app).hold_streaming(false);
    through_the_tunnel(&mut app, &mut shell);
    let (ticked, clock, _) = ticks(&app);
    assert!(
        ticked > landed.0,
        "physics steps again once the cells are in"
    );
    assert!(
        app.timer.cur_time - clock < 0.1,
        "the body's clock is brought up to the frame's: {clock} at {}",
        app.timer.cur_time
    );
}

/// Behaviour: world.landblock-arrival.an-arriving-player-waits-for-the-blocks-statics-and-stands-on-them
///
/// **A player portalled onto the top of a dais whose block is still loading waits out of the world
/// until the block is whole, and then stands on the dais, never inside it.** The Holtburg
/// Redoubt's hall is kept loading for two seconds after the server's teleport onto its dais: the
/// body is in no cell meanwhile, held at the place it was sent to. Once the block is built, the
/// body stands on the dais top, 0.92 m above the floor, where a teleport there puts it when the
/// block is already whole. Put down at once, it lands on the floor under the missing dais and
/// stands inside it once the dais comes.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_player_portalled_onto_a_dais_whose_block_is_loading_waits_and_then_stands_on_it() {
    const DAIS_CELL: u32 = 0x0163_0137;
    const DAIS_TOP: f32 = -11.08;
    let (mut app, mut shell) = logged_in();
    let body = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let b = c.world.get(c.handle).expect("the body");
        (b.cell, b.position.frame.origin)
    };

    sim_mut(&mut app).hold_streaming(true);
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(DAIS_CELL, Vec3::new(47.0, -25.75, DAIS_TOP), 1),
    );
    let until = app.timer.cur_time + 2.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
        let (cell, at) = body(&app);
        assert_eq!(
            cell, None,
            "the body entered a block whose statics are missing"
        );
        assert_eq!(
            at,
            Vec3::new(47.0, -25.75, DAIS_TOP),
            "the body left the place it was sent to"
        );
    }

    sim_mut(&mut app).hold_streaming(false);
    through_the_tunnel(&mut app, &mut shell);
    let until = app.timer.cur_time + 1.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
    }
    // On the dais top, where a teleport to the same spot puts the body when the block is already
    // whole: the placement's own nudge (0.8 m here) clears the body's spheres.
    let (cell, at) = body(&app);
    assert_eq!(
        cell,
        Some(CellId(DAIS_CELL)),
        "the body is not in the dais's cell"
    );
    assert!(
        (at.z - DAIS_TOP).abs() < 0.1
            && pyreal_primitives::num::math::hypotf(at.x - 47.0, at.y + 25.75) < 1.0,
        "the body stands at {at:?}, not on the dais top at z {DAIS_TOP}"
    );
}

/// Behaviour: movement.teleport.a-refused-arrival-stays-where-it-was-put-and-walks-out
///
/// **A teleport to a place the body cannot be put down at, whose block is still loading, keeps
/// the body at that place once the block is whole: in the room and live, not out of the world.**
/// The training academy's first room, its feet sent 0.45 m under the floor, with the block kept
/// loading for two seconds after the server's teleport.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_refused_arrival_that_waited_for_its_block_stays_where_it_was_put() {
    const ROOM: u32 = 0x7F03_0100;
    let (mut app, mut shell) = logged_in();
    let body = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let b = c.world.get(c.handle).expect("the body");
        (b.cell, b.position.frame.origin)
    };
    // Premise: put down above the floor, the body stands on it.
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(ROOM, Vec3::new(150.0, -230.0, -11.3), 1),
    );
    through_the_tunnel(&mut app, &mut shell);
    let floor = body(&app).1;
    // Away, and back to the same spot 0.45 m under the floor while the block loads.
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(AWAY, Vec3::new(12.0, 12.0, 300.0), 2),
    );
    through_the_tunnel(&mut app, &mut shell);
    let sunk = Vec3::new(floor.x, floor.y, floor.z - 0.45);
    sim_mut(&mut app).hold_streaming(true);
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(&mut app, &mut shell, &teleport_to(ROOM, sunk, 3));
    let until = app.timer.cur_time + 2.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
        assert_eq!(
            body(&app).0,
            None,
            "the body entered a block whose statics are missing"
        );
    }
    sim_mut(&mut app).hold_streaming(false);
    through_the_tunnel(&mut app, &mut shell);
    let (cell, at) = body(&app);
    assert_eq!(cell, Some(CellId(ROOM)), "the body is out of the room");
    assert!(
        (at.x - sunk.x).abs() < 1e-3 && (at.y - sunk.y).abs() < 1e-3,
        "the body is not where it was sent: {at:?} against {sunk:?}"
    );
}

/// Frames, as the window's own pace spaces them, on one shared reading: each frame takes the
/// milliseconds it was paced to, a full-rate frame a sixtieth of a second. Never sleeps.
#[derive(Clone, Default)]
struct PacedTime(std::rc::Rc<std::cell::Cell<(f64, f64)>>);

impl PacedTime {
    /// Seconds since it was made.
    fn now(&self) -> f64 {
        self.0.get().0
    }

    fn took(&self, ms: u32) -> u32 {
        let step = if ms == 0 {
            1.0 / 60.0
        } else {
            f64::from(ms) / 1e3
        };
        let (now, _) = self.0.get();
        self.0.set((now + step, step));
        ms
    }
}

impl crate::platform::clock::Pacer for PacedTime {
    fn frame_sleep(&mut self, _is_active_app: bool) -> u32 {
        self.took(0)
    }
    fn spaced_frame_sleep(&mut self, frame_ms: u32) -> u32 {
        self.took(frame_ms)
    }
    fn woken_frame_sleep(
        &mut self,
        frame_ms: u32,
        _wait: &mut dyn FnMut(std::time::Duration) -> bool,
    ) -> u32 {
        self.took(frame_ms)
    }
}

impl crate::platform::clock::Clock for PacedTime {
    fn monotonic_secs(&self) -> f64 {
        self.now()
    }
    fn tick_ms(&self) -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let ms = (self.now() * 1e3) as u32;
        ms
    }
    fn unix_time(&self) -> Option<std::time::Duration> {
        crate::platform::clock::system_unix_time()
    }
    fn utc_offset_secs(&self, _at: i64) -> i32 {
        0
    }
    fn fixed_step(&self) -> Option<f64> {
        Some(match self.0.get().1 {
            0.0 => 1.0 / 60.0,
            step => step,
        })
    }
}

/// [`logged_in`] with its frames spaced as the window's pace asks ([`PacedTime`]) and a device that
/// places a jump behind portal space over two seconds of drawn frames, as a few milliseconds a
/// frame does.
fn logged_in_paced() -> (App<NullShell>, NullShell, PacedTime) {
    let (mut app, shell) = logged_in();
    let time = PacedTime::default();
    app.clock = Box::new(time.clone());
    app.pacer = Box::new(time.clone());
    sim_mut(&mut app).place_jumps_over(120);
    (app, shell, time)
}

/// Seconds a portal trip takes, from the server's two messages to the world drawn again.
fn trip_seconds(
    app: &mut App<NullShell>,
    shell: &mut NullShell,
    time: &PacedTime,
    cell: u32,
    at: Vec3,
    teleport_ts: u16,
) -> f64 {
    let began = time.now();
    object_step(app, shell, &teleport_coming());
    object_step(app, shell, &teleport_to(cell, at, teleport_ts));
    while app.teleport.anim.state == TeleportAnimState::Off {
        assert!(app.frame(shell));
    }
    through_the_tunnel(app, shell);
    time.now() - began
}

/// Behaviour: world.teleport.a-trip-in-the-background-ends-as-soon-as-in-front
///
/// **A portal trip taken while the window is in the background, with Limit Background FPS
/// on, ends as soon as one taken with the window in front.** The device places the destination
/// behind portal space a few milliseconds a drawn frame, so a trip whose frames were slowed to two
/// a second sat in portal space thirty times as long. The trip's frames now run at full rate
/// wherever the window is, and the frames after it are slowed again.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_portal_trip_in_the_background_ends_as_soon_as_one_in_front() {
    use pyreal_client_contract::options::{background, store};
    let (mut app, mut shell, time) = logged_in_paced();
    assert!(store::set_value(
        background::SLOW_DOWN_IN_BACKGROUND,
        pyreal_client_contract::view::PrefValue::Int(background::LEAST)
    ));

    app.pump.state.is_active_app = true;
    let in_front = trip_seconds(
        &mut app,
        &mut shell,
        &time,
        AWAY,
        Vec3::new(12.0, 12.0, 300.0),
        1,
    );

    app.pump.state.is_active_app = false;
    let in_background = trip_seconds(
        &mut app,
        &mut shell,
        &time,
        HOME,
        Vec3::new(96.0, 96.0, 300.0),
        2,
    );
    assert!(
        in_background < in_front + 1.0,
        "a trip in the background took {in_background:.1} s, one in front {in_front:.1} s"
    );

    let before = time.now();
    assert!(app.frame(&mut shell));
    assert!(
        time.now() - before > 0.4,
        "the frames after the trip are slowed again"
    );
    store::clear();
}

/// Behaviour: world.teleport.a-trip-ends-when-low-power-begins-on-the-way
///
/// **A portal trip ends when Low-Power Mode begins while its destination is being placed, about as
/// soon as one taken in front.** The window goes to the background a few frames into the trip, with
/// Low-Power set to show there: it draws no world, so the device places no more of the
/// destination, and portal space waited on it until the window came back. It now waits only on
/// what the frame itself builds, and the trip's frames tick quickly. The frame it ends in waits out
/// Low-Power's own one-second tick.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_portal_trip_ends_when_low_power_begins_on_the_way() {
    let (mut app, mut shell, time) = logged_in_paced();
    app.set_background_low_power(true);
    app.pump.state.is_active_app = true;
    let in_front = trip_seconds(
        &mut app,
        &mut shell,
        &time,
        AWAY,
        Vec3::new(12.0, 12.0, 300.0),
        1,
    );

    let began = time.now();
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(HOME, Vec3::new(96.0, 96.0, 300.0), 2),
    );
    for _ in 0..10 {
        assert!(app.frame(&mut shell));
    }
    assert!(
        app.present.loading_destination(),
        "the destination is being placed when the window goes to the background"
    );

    app.pump.state.is_active_app = false;
    through_the_tunnel(&mut app, &mut shell);
    assert!(app.low_power.showing(), "Low-Power shows");
    let took = time.now() - began;
    assert!(
        took < in_front + 1.5,
        "the trip took {took:.1} s, one in front {in_front:.1} s"
    );
}

/// The world's scene steps the body's scripts and timed hooks once a frame, after the frame's
/// object sync; a presentation with no device leaves that to the caller. Steps them at the
/// frame's time as the scene does and answers how see-through the body is: 1.0 unseen, 0.0 solid.
fn body_see_through(app: &App<NullShell>) -> f32 {
    let c = app
        .world
        .as_ref()
        .expect("a world")
        .character
        .as_ref()
        .expect("a body");
    c.update_scripts(LocalTime(app.timer.cur_time));
    let mut d = c.driver_mut();
    d.update_fp_hooks();
    see_through(&d)
}

/// How see-through a body is, over its parts: 1.0 when every part is unseen, 0.0 when every part
/// is solid.
fn see_through(d: &pyreal_animation::MotionDriver) -> f32 {
    let parts = &d.part_array.parts;
    if parts.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let n = parts.len() as f32;
    parts
        .iter()
        .map(|p| {
            if p.no_draw() {
                1.0
            } else {
                p.material.map_or(0.0, |m| m.translucency)
            }
        })
        .sum::<f32>()
        / n
}

/// Behaviour: world.teleport.a-body-hidden-on-the-way-stays-unseen-until-it-fades-in
///
/// **A player portalled to a place whose cells are still loading stops at once, and the server's
/// hide, which lands while he waits out of the world, keeps him unseen from the tunnel's end
/// until the server unhides him; then he fades in from unseen.** Running on auto-run, the player
/// is sent onto the Holtburg Redoubt's dais while its block is kept loading for two seconds,
/// with the server's `0xF751`, `0xF748` and `0xF74B` hide in one frame. The teleport turns the
/// run off and the body stands, before the tunnel starts; the body's animation is stepped again
/// before the tunnel ends. From the first frame the world is drawn again until the unhide, the
/// body is fully see-through, never solid; the unhide, sent once the client has said it has
/// arrived, starts the fade at fully see-through and the body is solid within the fade's 0.75 s.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_player_hidden_while_he_waits_for_his_cells_stays_unseen_until_he_fades_in() {
    use pyreal_animation::command::MotionCommand;
    const DAIS_CELL: u32 = 0x0163_0137;
    let (mut app, mut shell) = logged_in();
    let motion = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let d = c.driver();
        (d.motion_table.state.substate, c.stats.physics_ticks)
    };
    let _ = app.movement.lists.set_auto_run(true);
    app.movement.apply_current_movement(&mut app.char_input);
    for _ in 0..30 {
        assert!(app.frame(&mut shell));
        assert_eq!(
            body_see_through(&app),
            0.0,
            "the body is solid before the portal"
        );
    }
    assert_ne!(
        motion(&app).0,
        MotionCommand::READY,
        "the body runs into the portal"
    );

    sim_mut(&mut app).hold_streaming(true);
    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(DAIS_CELL, Vec3::new(47.0, -25.75, -11.08), 1),
    );
    object_step(&mut app, &mut shell, &state_of(PLAYER, HIDDEN_WORD, 1));
    // The motion reset: at the teleport, before the tunnel starts.
    let (stood, landed) = motion(&app);
    assert_eq!(stood, MotionCommand::READY, "the teleport stood the body");
    assert!(
        !app.movement.lists.auto_run,
        "the teleport turned the run off"
    );
    assert!(
        !app.teleport.anim.state.is_tunnel(),
        "before the tunnel starts"
    );

    let until = app.timer.cur_time + 2.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
        let _ = body_see_through(&app);
    }
    sim_mut(&mut app).hold_streaming(false);

    let asked = app.teleport.login_completes;
    let mut tunnel_end = None;
    let mut fade: Vec<(f64, f32)> = Vec::new();
    let mut frames = 0;
    while fade.last().is_none_or(|f| f.1 > 0.0) {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 1500, "the body never faded in");
        let alpha = body_see_through(&app);
        let drawn = !app.teleport.world_hidden();
        if !fade.is_empty() {
            fade.push((app.timer.cur_time, alpha));
            continue;
        }
        if drawn && tunnel_end.is_none() {
            tunnel_end = Some(app.timer.cur_time);
            assert!(
                motion(&app).1 > landed,
                "the body's animation stood it before the tunnel ended"
            );
        }
        if drawn {
            assert_eq!(
                alpha, 1.0,
                "the world is drawn at t={:.3} with the body {alpha} see-through before its \
                 unhide",
                app.timer.cur_time
            );
        }
        if app.teleport.login_completes > asked && !app.teleport.login_complete_owed() {
            // The client has said it has arrived; the server unhides the body.
            object_step(&mut app, &mut shell, &state_of(PLAYER, SHOWN_WORD, 2));
            assert!(app.frame(&mut shell));
            let alpha = body_see_through(&app);
            assert_eq!(alpha, 1.0, "the fade starts from fully see-through");
            fade.push((app.timer.cur_time, alpha));
        }
    }
    let tunnel_end = tunnel_end.expect("the world was drawn again");
    let (start, _) = fade[0];
    let (solid, _) = *fade.last().expect("the fade");
    assert!(tunnel_end < start, "the fade starts after the tunnel ends");
    assert!(
        fade.windows(2).all(|w| w[1].1 <= w[0].1),
        "the fade only ever clears: {fade:?}"
    );
    assert!(
        solid - start <= 0.75 + 1.0 / 30.0,
        "solid {:.3} s after the fade started",
        solid - start
    );
}

/// Behaviour: world.teleport.a-body-hidden-on-the-way-stays-unseen-until-it-fades-in
///
/// **Another body the server hides while it is out of this client's world is unseen once it
/// enters.** A human body is sent onto the Holtburg Redoubt's dais, a block this client has not
/// loaded, so it stands in no cell; the server hides it there. The player then portals to the
/// dais: once the block is in, the body stands in its cell, fully see-through, within a few frames
/// of the tunnel's end.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_body_hidden_while_it_has_no_cell_is_unseen_once_it_enters() {
    const OTHER: ObjectId = ObjectId(0x5000_0F31);
    const DAIS_CELL: u32 = 0x0163_0137;
    let (mut app, mut shell) = logged_in();
    let other = |app: &App<NullShell>| {
        let ws = app.world.as_ref().expect("a world");
        let o = ws.objects.get(&OTHER).expect("the other body");
        let translucency = see_through(&o.sim.driver.borrow());
        let c = ws.character.as_ref().expect("a body");
        let cell = o
            .sim
            .physics_handle
            .and_then(|h| c.world.get(h))
            .and_then(|b| b.cell);
        (cell, translucency)
    };
    object_step(
        &mut app,
        &mut shell,
        &create_with_scripts_at(
            OTHER,
            0x0200_0001,
            0x0408,
            DAIS_CELL,
            Vec3::new(45.0, -25.75, -11.08),
            Some(HUMAN_SCRIPTS),
        ),
    );
    assert!(app.frame(&mut shell));
    assert_eq!(other(&app).0, None, "the body stands in no cell");
    object_step(&mut app, &mut shell, &state_of(OTHER, HIDDEN_WORD, 1));
    for _ in 0..3 {
        assert!(app.frame(&mut shell));
    }
    assert_eq!(other(&app).0, None, "the body is still out of the world");

    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(DAIS_CELL, Vec3::new(47.0, -25.75, -11.08), 1),
    );
    through_the_tunnel(&mut app, &mut shell);
    // Pyreal gives the body its physics a couple of frames after the tunnel ends, as the world
    // begins to fade in.
    let mut frames = 0;
    while other(&app).0.is_none() {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 10, "the body never entered");
    }
    let (cell, translucency) = other(&app);
    assert_eq!(cell, Some(CellId(DAIS_CELL)), "the body entered its cell");
    assert_eq!(translucency, 1.0, "the body entered unseen");
}

/// Behaviour: world.teleport.a-players-effects-wait-while-he-is-out-of-the-world
///
/// **An effect the server plays on the player takes no step while he is out of every cell or the
/// client blocks for the cells round him, and runs once he stands in the world again, every step
/// whose time has passed at once.** The player is portalled to a block well away whose cells are
/// kept loading, and the server's hide is queued on him there. Two seconds out of every cell; then his own block is built, so he stands in a cell
/// while the blocks round him still load; then they are built too. The hide takes no step until
/// the first frame he stands in a cell with nothing to wait for, and on that frame all of it runs
/// and he is fully see-through.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_players_effect_waits_while_he_is_out_of_the_world_and_runs_once_he_is_back() {
    let (mut app, mut shell) = logged_in();
    let state = |app: &App<NullShell>| {
        let c = app
            .world
            .as_ref()
            .expect("a world")
            .character
            .as_ref()
            .expect("a body");
        let cell = c.world.get(c.handle).and_then(|b| b.cell);
        (cell, c.blocking_for_cells, c.driver().scripts.is_empty())
    };
    // Pyreal steps the body's scripts in the frame itself, and a play-script message for a body
    // out of every cell is dropped, so the hide is queued as the server's hide state queues it
    // while he waits out of the world: through his script table.
    sim_mut(&mut app).hold_streaming(true);
    portal(&mut app, &mut shell);
    assert!(app.frame(&mut shell));
    assert_eq!(state(&app).0, None, "the player waits out of every cell");
    let queued = app
        .world
        .as_mut()
        .expect("a world")
        .play_hidden_script(PLAYER, u32::try_from(HIDE_SCRIPT).expect("a script type"));
    assert!(queued, "the hide is queued");
    assert!(!state(&app).2, "the effect is queued on him");
    let until = app.timer.cur_time + 2.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
        assert_eq!(
            body_see_through(&app),
            0.0,
            "the effect ran while the player was out of the world"
        );
        assert_eq!(state(&app).0, None, "the player waits out of every cell");
    }

    // His own block, and not yet the blocks round it.
    let store = std::sync::Arc::clone(&app.store);
    let ws = app.world.as_mut().expect("a world");
    app.present
        .as_any_mut()
        .downcast_mut::<SimPresentation>()
        .expect("the sim presentation")
        .stream_block(ws, &store, CellId(AWAY).landblock());
    let mut blocked_in_a_cell = 0;
    for _ in 0..30 {
        assert!(app.frame(&mut shell));
        let (cell, blocking, _) = state(&app);
        let alpha = body_see_through(&app);
        assert!(blocking, "the blocks round the player are still loading");
        if cell.is_some() {
            blocked_in_a_cell += 1;
        }
        assert_eq!(
            alpha, 0.0,
            "the effect ran with the player in cell {cell:?} while the cells round him loaded"
        );
    }
    assert!(
        blocked_in_a_cell > 0,
        "the player stood in his cell while the cells round him loaded"
    );

    sim_mut(&mut app).hold_streaming(false);
    let mut frames = 0;
    loop {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 1200, "the player never stood in the world again");
        let (cell, blocking, _) = state(&app);
        let alpha = body_see_through(&app);
        if cell.is_some() && !blocking {
            assert_eq!(
                alpha, 1.0,
                "the effect runs on the first frame the player stands in the world"
            );
            assert!(
                state(&app).2,
                "every step of the effect whose time has passed runs at once"
            );
            break;
        }
        assert_eq!(
            alpha, 0.0,
            "the effect ran with the player in cell {cell:?} while blocking was {blocking}"
        );
    }
}

/// A Dirty Fighting look the world plays on a body reaches the interface with the body's id; the
/// body's other looks do not.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_dirty_fighting_look_reaches_the_interface_by_the_body_it_played_on() {
    const OTHER: ObjectId = ObjectId(0x5000_0F32);
    let (mut app, mut shell) = logged_in();
    object_step(
        &mut app,
        &mut shell,
        &create_with_scripts_at(
            OTHER,
            0x0200_0001,
            0x0408,
            HOME,
            Vec3::new(98.0, 96.0, 0.0),
            Some(HUMAN_SCRIPTS),
        ),
    );
    assert!(app.frame(&mut shell));
    app.objects.world.proc_scripts.take();
    object_step(&mut app, &mut shell, &play_script_type(OTHER, HIDE_SCRIPT));
    object_step(&mut app, &mut shell, &play_script_type(OTHER, 173));
    assert!(app.frame(&mut shell));
    assert_eq!(app.objects.world.proc_scripts.take(), [(OTHER, 173)]);
}

/// Behaviour: rendering.effects.a-play-script-for-an-object-in-no-cell-plays-nothing
///
/// **An effect the server plays on an object it has put where this client stands it in no cell
/// is dropped; once it stands in a cell, the same effect plays.** A body is sent onto the
/// Holtburg Redoubt's dais, a block this client has not loaded, so it keeps the position it was
/// sent and stands in no cell; the server's `0xF755` hide on it there plays nothing, before or
/// after the player's portal trip to the dais brings it into its cell. Sent again once it stands
/// there, the hide makes it fully see-through.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_play_script_for_an_object_in_no_cell_is_dropped_and_plays_once_it_has_one() {
    const OTHER: ObjectId = ObjectId(0x5000_0F31);
    const DAIS_CELL: u32 = 0x0163_0137;
    let (mut app, mut shell) = logged_in();
    let other = |app: &App<NullShell>| {
        let ws = app.world.as_ref().expect("a world");
        let o = ws.objects.get(&OTHER).expect("the other body");
        let c = ws.character.as_ref().expect("a body");
        let cell = c
            .world
            .by_object_id(OTHER)
            .and_then(|h| c.world.get(h))
            .and_then(|b| b.cell);
        let d = o.sim.driver.borrow();
        (
            cell,
            o.sim.position.is_some(),
            see_through(&d),
            d.scripts.is_empty(),
        )
    };
    object_step(
        &mut app,
        &mut shell,
        &create_with_scripts_at(
            OTHER,
            0x0200_0001,
            0x0408,
            DAIS_CELL,
            Vec3::new(45.0, -25.75, -11.08),
            Some(HUMAN_SCRIPTS),
        ),
    );
    for _ in 0..3 {
        assert!(app.frame(&mut shell));
    }
    let (cell, placed, _, _) = other(&app);
    assert_eq!(cell, None, "the body stands in no cell");
    assert!(placed, "the body keeps the position it was sent");

    object_step(&mut app, &mut shell, &play_script_type(OTHER, HIDE_SCRIPT));
    for _ in 0..3 {
        assert!(app.frame(&mut shell));
        let (_, _, translucency, idle) = other(&app);
        assert!(idle, "the effect was queued on a body in no cell");
        assert_eq!(translucency, 0.0, "the effect ran on a body in no cell");
    }

    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(
        &mut app,
        &mut shell,
        &teleport_to(DAIS_CELL, Vec3::new(47.0, -25.75, -11.08), 1),
    );
    through_the_tunnel(&mut app, &mut shell);
    // Pyreal gives the body its physics a couple of frames after the tunnel ends.
    let mut frames = 0;
    while other(&app).0.is_none() {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 10, "the body never entered");
    }
    let (cell, _, translucency, _) = other(&app);
    assert_eq!(cell, Some(CellId(DAIS_CELL)), "the body entered its cell");
    assert_eq!(translucency, 0.0, "the dropped effect never ran");

    object_step(&mut app, &mut shell, &play_script_type(OTHER, HIDE_SCRIPT));
    let mut frames = 0;
    while other(&app).2 != 1.0 {
        assert!(app.frame(&mut shell));
        frames += 1;
        assert!(frames < 60, "the effect never ran on a body in its cell");
    }
}

/// Where the player's body stands: its cell and its place in it.
fn standing(app: &App<NullShell>) -> (u32, Vec3) {
    let p = app
        .world
        .as_ref()
        .expect("a world")
        .character
        .as_ref()
        .expect("a body")
        .position();
    (p.cell.0, p.frame.origin)
}

/// Behaviour: world.teleport.a-teleport-to-where-the-player-stands-ends-like-any-other
///
/// **A teleport to the very place the player stands plays the portal tunnel and ends it, as one
/// anywhere else does.** Logged in at Holtburg and standing still, the server sends what an
/// administrator's teleport to that spot brings: `Effects_PlayerTeleport` (`0xF751`), the player's
/// `Movement_PositionEvent` (`0xF748`) at the spot he stands on with the teleport stamp advanced,
/// and the `Item_SetState` (`0xF74B`) that hides him. The tunnel plays, ends on the world, and the
/// client says once that it has arrived; the body is where it stood.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_teleport_to_where_the_player_stands_plays_the_tunnel_and_ends_it() {
    let (mut app, mut shell) = logged_in();
    for _ in 0..30 {
        assert!(app.frame(&mut shell));
    }
    let (cell, at) = standing(&app);
    let arrived = app.teleport.login_completes;

    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(&mut app, &mut shell, &teleport_to(cell, at, 1));
    object_step(&mut app, &mut shell, &state_of(PLAYER, HIDDEN_WORD, 1));
    assert!(app.frame(&mut shell));
    assert!(
        app.teleport.anim.state.is_tunnel(),
        "the teleport starts the tunnel: {:?}",
        app.teleport.anim.state
    );
    through_the_tunnel(&mut app, &mut shell);
    assert!(!app.teleport.teleport_in_progress(), "the teleport is over");
    assert_eq!(
        app.teleport.tunnels_played, 2,
        "one tunnel for the teleport"
    );
    assert_eq!(
        app.teleport.login_completes,
        arrived + 1,
        "the client says once that it has arrived"
    );
    let (now_cell, now_at) = standing(&app);
    assert_eq!(now_cell, cell, "the body is in the cell it stood in");
    assert!(
        (now_at.x - at.x).abs() < 0.05 && (now_at.y - at.y).abs() < 0.05,
        "the body is where it stood: {now_at:?} against {at:?}"
    );
}

/// Behaviour: world.teleport.the-servers-unhide-ends-the-wait-for-a-teleport
///
/// **While the client waits for a teleport to land, the server unhiding the player ends the wait,
/// as a position with a newer teleport stamp does.** Logged in at Holtburg, the server sends
/// `Effects_PlayerTeleport` (`0xF751`) and the `Item_SetState` (`0xF74B`) that hides the player,
/// and then, with no position of his to follow, the one that unhides him. The tunnel the teleport
/// started ends on the world and the client says it has arrived. A hide alone, or a state that
/// is not newer than the one held, ends nothing.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn the_servers_unhide_ends_the_wait_for_a_teleport_with_no_position() {
    let (mut app, mut shell) = logged_in();
    let arrived = app.teleport.login_completes;

    object_step(&mut app, &mut shell, &teleport_coming());
    object_step(&mut app, &mut shell, &state_of(PLAYER, HIDDEN_WORD, 2));
    // An unhide older than the hide is refused, and refused it ends nothing.
    object_step(&mut app, &mut shell, &state_of(PLAYER, SHOWN_WORD, 1));
    let until = app.timer.cur_time + 10.0;
    while app.timer.cur_time < until {
        assert!(app.frame(&mut shell));
    }
    assert!(
        app.teleport.teleport_in_progress(),
        "a hide, or a stale unhide, does not end the wait"
    );
    assert!(app.teleport.anim.state.is_tunnel(), "still in the tunnel");

    object_step(&mut app, &mut shell, &state_of(PLAYER, SHOWN_WORD, 3));
    through_the_tunnel(&mut app, &mut shell);
    assert!(!app.teleport.teleport_in_progress(), "the teleport is over");
    assert_eq!(
        app.teleport.login_completes,
        arrived + 1,
        "the client says it has arrived"
    );
}

/// The server's word that a portal was used too soon after a teleport reaches the travel, with the
/// use's end or as an error of its own; another refusal is not taken for it.
#[test]
#[cfg_attr(
    not(feature = "retail-dats"),
    ignore = "reads the retail dats: --features retail-dats"
)]
fn a_portal_used_too_soon_after_a_teleport_is_told_to_the_travel() {
    fn ui_event<M: pyreal_protocol::Message>(m: &M) -> SessionEvent {
        SessionEvent::UiEvent {
            opcode: M::OPCODE,
            blob: pyreal_protocol::write_blob(m).expect("encodes"),
        }
    }
    let (mut app, mut shell) = logged_in();
    let too_soon = crate::travel::TELEPORTED_TOO_RECENTLY;
    let done = |failure_type| ui_event(&pyreal_protocol::objects::ItemUseDone { failure_type });
    let error =
        |error_type| ui_event(&pyreal_protocol::comms::CommunicationWeenieError { error_type });
    for (event, told) in [
        (done(too_soon), true),
        (error(too_soon), true),
        (done(crate::travel::PORTAL_REFUSALS[0]), false),
    ] {
        app.travel_too_recent = false;
        app.held_events.push_back(event);
        let now = LocalTime(app.timer.cur_time);
        app.deliver_session_events(&mut shell, now);
        assert_eq!(app.travel_too_recent, told);
    }
}
