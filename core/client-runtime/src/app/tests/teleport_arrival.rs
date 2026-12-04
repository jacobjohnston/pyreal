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

/// `Item_CreateObject 0xF745` for the player at `cell`.
fn create_player_at(cell: u32, origin: Vec3) -> SessionEvent {
    create_at(PLAYER, 0x0200_0001, 0, cell, origin)
}

/// `Item_CreateObject 0xF745` for `id` at `cell`, of setup `setup` and physics state `state`.
pub(super) fn create_at(
    id: ObjectId,
    setup: u32,
    state: u32,
    cell: u32,
    origin: Vec3,
) -> SessionEvent {
    let mut p = ObjectCreatePayload {
        id,
        ..ObjectCreatePayload::default()
    };
    p.physicsdesc.bitfield |= physicsdesc::flags::SETUP | physicsdesc::flags::POSITION;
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

/// One message as the frame's object step hands it on: to the object tables, to the teleport
/// state (told when the player's position was accepted), then the player's own teleport and
/// movement tail.
pub(super) fn object_step(app: &mut App<NullShell>, shell: &mut NullShell, event: &SessionEvent) {
    let now = LocalTime(app.timer.cur_time);
    let accepted = app.objects.stats.player_positions_accepted;
    app.objects.apply_event(event, now);
    app.teleport.apply_events(std::slice::from_ref(event));
    if app.objects.stats.player_positions_accepted > accepted {
        app.teleport.player_position_accepted();
    }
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
/// **A portal trip taken while the window is in the background, with Slow Down in the Background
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
        pyreal_client_contract::view::PrefValue::Bool(true)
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
