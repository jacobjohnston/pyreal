use pyreal_client_model::World;
use pyreal_client_net::client_session::testing::MockTransport;
use pyreal_client_net::client_session::{Session, SessionEvent};
use pyreal_primitives::{CellId, LocalTime, ObjectId, ServerTime};
use pyreal_protocol::objects::{ItemCreateObject, ItemDeleteObject, ObjectCreatePayload};
use pyreal_protocol::types::{
    physicsdesc::flags, AppraisalProfile, ObjDesc, PhysicsDesc, PositionWire, PublicWeenieDesc,
};
use pyreal_protocol::{write_body, Opcode};
use pyreal_rules::weenie::{bitfield, item_type};

use super::{ObjectStream, ServerView};

const PLAYER: ObjectId = ObjectId(0x5000_0001);
const MONSTER: ObjectId = ObjectId(0x8000_0001);
/// A dungeon room, one it lists as seen, and one it does not.
const ROOM: u32 = 0x0112_0100;
const NEXT: u32 = 0x0112_0101;
const FAR: u32 = 0x0112_0150;

fn create(s: &mut ObjectStream, id: ObjectId, cell: u32, creature: bool, now: f64) {
    let physicsdesc = PhysicsDesc {
        bitfield: flags::SETUP | flags::POSITION,
        setup_id: Some(0x0200_0001),
        position: Some(PositionWire {
            objcell_id: cell,
            ..PositionWire::default()
        }),
        ..PhysicsDesc::default()
    };
    let mut wdesc = PublicWeenieDesc {
        name: "Olthoi Slayer".to_owned(),
        ..PublicWeenieDesc::default()
    };
    if creature {
        wdesc.obj_type = item_type::CREATURE;
        wdesc.bitfield = bitfield::ATTACKABLE;
    }
    let body = write_body(&ItemCreateObject(ObjectCreatePayload {
        id,
        objdesc: ObjDesc::default(),
        physicsdesc,
        wdesc,
    }))
    .expect("encode");
    s.apply_event(
        &SessionEvent::WorldObject {
            opcode: Opcode::ITEM_CREATE_OBJECT,
            body,
        },
        LocalTime(now),
    );
}

/// The player in `ROOM` and a monster in `cell`, both heard of at time 0.
fn with_monster(cell: u32) -> ObjectStream {
    let mut s = ObjectStream::new();
    s.apply_event(&SessionEvent::PlayerCreated(PLAYER), LocalTime(0.0));
    create(&mut s, PLAYER, ROOM, false, 0.0);
    create(&mut s, MONSTER, cell, true, 0.0);
    s.world.publish_physics_cell(PLAYER, Some(CellId(ROOM)));
    s
}

fn dungeon(stabs: &[CellId]) -> Option<ServerView<'_>> {
    Some(ServerView {
        cell: CellId(ROOM),
        stabs,
        outside: false,
    })
}

fn tick(s: &mut ObjectStream, now: f64) {
    s.use_time(ServerTime(now), None::<&mut Session<MockTransport>>);
}

fn holds(s: &ObjectStream) -> bool {
    s.presence(MONSTER).is_some()
}

#[test]
fn a_monster_out_of_view_for_thirty_seconds_is_taken_out() {
    let mut s = with_monster(FAR);
    let seen = [CellId(NEXT)];
    s.watch_view(1.0, dungeon(&seen));
    tick(&mut s, 30.9);
    assert!(holds(&s), "not yet");
    tick(&mut s, 31.0);
    assert!(!holds(&s));
    assert!(s.world.weenie(MONSTER).is_none());
    assert_eq!(s.stats.ghosts_forgotten, 1);
    assert_eq!(s.take_ghost_lines().len(), 1);
}

/// A corpse the player walks away from and comes back to is as they left it.
#[test]
fn a_corpse_forgotten_out_of_view_keeps_its_loot_count_until_the_server_disowns_it() {
    let mut s = with_monster(FAR);
    let left = std::collections::BTreeSet::from([ObjectId(0x8000_0099)]);
    s.world.corpse_items_seen.insert(MONSTER, left.clone());
    s.watch_view(1.0, dungeon(&[]));
    tick(&mut s, 31.0);
    assert!(!holds(&s), "the premise");
    assert_eq!(s.world.corpse_items_seen.get(&MONSTER), Some(&left));
    create(&mut s, MONSTER, NEXT, false, 40.0);
    s.world.disowned.push(MONSTER);
    tick(&mut s, 41.0);
    assert!(!holds(&s), "the premise");
    assert_eq!(s.world.corpse_items_seen.get(&MONSTER), None);
}

/// A teleport's release gives what it leaves behind 25 seconds; the forgetting waits for that.
#[test]
fn an_object_released_with_a_deadline_waits_out_that_deadline() {
    let mut s = with_monster(FAR);
    let seen = [CellId(NEXT)];
    s.watch_view(1.0, dungeon(&seen));
    s.world.schedule_destroy(MONSTER, ServerTime(20.0));
    tick(&mut s, 40.0);
    assert!(holds(&s), "released at 20 s, it goes at 45 s");
    assert_eq!(s.stats.ghosts_forgotten, 0);
    tick(&mut s, 45.1);
    assert!(!holds(&s), "gone at its own deadline");
    assert_eq!(
        s.stats.ghosts_forgotten, 0,
        "by the release, not the forgetting"
    );
}

#[test]
fn a_monster_in_a_room_seen_from_here_stays() {
    let mut s = with_monster(NEXT);
    let seen = [CellId(NEXT)];
    s.watch_view(1.0, dungeon(&seen));
    tick(&mut s, 100.0);
    assert!(holds(&s));
}

#[test]
fn coming_back_into_view_starts_the_time_again() {
    let mut s = with_monster(FAR);
    s.watch_view(1.0, dungeon(&[]));
    s.watch_view(20.0, dungeon(&[CellId(FAR)]));
    s.watch_view(25.0, dungeon(&[]));
    tick(&mut s, 54.0);
    assert!(holds(&s));
    tick(&mut s, 55.0);
    assert!(!holds(&s));
}

#[test]
fn one_the_server_still_speaks_of_stays() {
    let mut s = with_monster(FAR);
    s.watch_view(1.0, dungeon(&[]));
    s.heard_of(&MONSTER.0.to_le_bytes(), 20.0);
    tick(&mut s, 45.0);
    assert!(holds(&s));
}

#[test]
fn nothing_is_judged_while_the_player_is_between_places() {
    let mut s = with_monster(FAR);
    s.watch_view(1.0, dungeon(&[]));
    s.watch_view(10.0, None);
    tick(&mut s, 100.0);
    assert!(holds(&s));
}

#[test]
fn outdoors_the_landblocks_around_are_in_view() {
    let view = |cell| {
        Some(ServerView {
            cell: CellId(cell),
            stabs: &[],
            outside: true,
        })
    };
    let mut s = with_monster(0xA9B4_0001);
    s.watch_view(1.0, view(0xAAB5_0001));
    tick(&mut s, 100.0);
    assert!(holds(&s), "one landblock off");
    s.watch_view(101.0, view(0xABB4_0001));
    tick(&mut s, 131.0);
    assert!(!holds(&s), "two off");
}

fn answer(world: &mut World, profile: AppraisalProfile) {
    let mut out = pyreal_client_model::RecordingSink::default();
    world.set_appraise_info(MONSTER, profile, &mut out);
}

#[test]
fn an_answer_with_nothing_in_it_takes_the_monster_out() {
    let mut s = with_monster(ROOM);
    answer(
        &mut s.world,
        AppraisalProfile {
            success_flag: 1,
            ..AppraisalProfile::default()
        },
    );
    tick(&mut s, 1.0);
    assert!(holds(&s), "an answered look keeps it");
    answer(&mut s.world, AppraisalProfile::default());
    tick(&mut s, 2.0);
    assert!(!holds(&s));
    assert_eq!(s.stats.ghosts_gone, 1);
}

#[test]
fn a_quiet_monster_close_by_is_asked_after_now_and_then() {
    let mut s = with_monster(ROOM);
    s.ask_after_quiet_monsters_while(true);
    let mut session = Session::new(MockTransport::new());
    s.watch_view(0.5, dungeon(&[]));
    for t in 1..=9 {
        s.use_time(ServerTime(f64::from(t)), Some(&mut session));
    }
    assert_eq!(s.stats.ghost_asks, 0, "it has not been quiet long");
    for t in 10..=39 {
        s.use_time(ServerTime(f64::from(t)), Some(&mut session));
    }
    assert_eq!(s.stats.ghost_asks, 1);
    s.use_time(ServerTime(40.0), Some(&mut session));
    assert_eq!(s.stats.ghost_asks, 2);
}

#[test]
fn no_monster_is_asked_after_while_automation_is_off() {
    let mut s = with_monster(ROOM);
    let mut session = Session::new(MockTransport::new());
    s.watch_view(0.5, dungeon(&[]));
    for t in 1..=40 {
        s.use_time(ServerTime(f64::from(t)), Some(&mut session));
    }
    assert_eq!(s.stats.ghost_asks, 0, "an appraisal can wake a monster");
    s.ask_after_quiet_monsters_while(true);
    s.use_time(ServerTime(41.0), Some(&mut session));
    assert_eq!(s.stats.ghost_asks, 1);
}

/// The player outdoors in `cell`.
fn outdoors(cell: u32) -> Option<ServerView<'static>> {
    Some(ServerView {
        cell: CellId(cell),
        stabs: &[],
        outside: true,
    })
}

/// A monster one landblock off, last heard of at time 0, moving or not.
fn next_block_monster(moving: bool) -> ObjectStream {
    let mut s = with_monster(0xA9B4_0001);
    s.presences.get_mut(&MONSTER).expect("created").moving = Some(moving);
    s
}

#[test]
fn a_monster_that_walked_out_of_reach_mid_move_is_taken_out() {
    let mut s = next_block_monster(true);
    s.watch_view(1.0, outdoors(0xAAB5_0001));
    s.watch_view(4.0, outdoors(0xAAB5_0001));
    tick(&mut s, 29.0);
    assert!(holds(&s), "quiet for 4 s is no sign yet");
    s.watch_view(6.0, outdoors(0xAAB5_0001));
    tick(&mut s, 29.9);
    assert!(holds(&s), "counted from its last word, 30 s");
    tick(&mut s, 30.0);
    assert!(!holds(&s));
    assert_eq!(s.stats.ghosts_forgotten, 1);
    let lines = s.take_ghost_lines();
    assert!(lines[0].contains("walked out of reach"), "{lines:?}");
}

#[test]
fn a_monster_that_stopped_one_landblock_off_stays() {
    let mut s = next_block_monster(false);
    s.watch_view(10.0, outdoors(0xAAB5_0001));
    tick(&mut s, 100.0);
    assert!(holds(&s));
}

/// A moving monster on the player's own landblock is always sent its moves, so a quiet one has
/// stopped without a word.
#[test]
fn a_quiet_moving_monster_on_the_players_landblock_stays() {
    let mut s = next_block_monster(true);
    s.watch_view(10.0, outdoors(0xA9B4_0002));
    tick(&mut s, 100.0);
    assert!(holds(&s));
}

#[test]
fn a_word_from_the_server_brings_it_back_into_reach() {
    let mut s = next_block_monster(true);
    s.watch_view(10.0, outdoors(0xAAB5_0001));
    s.heard_of(&MONSTER.0.to_le_bytes(), 20.0);
    s.watch_view(20.5, outdoors(0xAAB5_0001));
    tick(&mut s, 45.0);
    assert!(holds(&s));
}

/// Only monsters: a moving NPC walking a round is left to the usual rule.
#[test]
fn a_moving_object_that_is_no_monster_stays() {
    let mut s = ObjectStream::new();
    s.apply_event(&SessionEvent::PlayerCreated(PLAYER), LocalTime(0.0));
    create(&mut s, PLAYER, ROOM, false, 0.0);
    create(&mut s, MONSTER, 0xA9B4_0001, false, 0.0);
    s.world.publish_physics_cell(PLAYER, Some(CellId(ROOM)));
    s.presences.get_mut(&MONSTER).expect("created").moving = Some(true);
    s.watch_view(10.0, outdoors(0xAAB5_0001));
    tick(&mut s, 100.0);
    assert!(holds(&s));
}

const FRIEND: ObjectId = ObjectId(0x5000_0002);

/// [`with_monster`] with another player in place of the monster.
fn with_friend(cell: u32) -> ObjectStream {
    let mut s = ObjectStream::new();
    s.apply_event(&SessionEvent::PlayerCreated(PLAYER), LocalTime(0.0));
    create(&mut s, PLAYER, ROOM, false, 0.0);
    create(&mut s, FRIEND, cell, true, 0.0);
    let friend = s.world.tables.weenies.get_mut(FRIEND).expect("the friend");
    friend.pwd.bitfield |= bitfield::PLAYER;
    s.world.publish_physics_cell(PLAYER, Some(CellId(ROOM)));
    s
}

/// The one line the log is given about the friend, who is gone.
fn friend_gone(s: &mut ObjectStream) -> String {
    assert!(s.presence(FRIEND).is_none(), "the premise");
    let lines = s.take_player_lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines[0].clone()
}

#[test]
fn another_player_the_client_forgets_is_told_to_the_log() {
    let mut s = with_friend(FAR);
    s.watch_view(1.0, dungeon(&[]));
    tick(&mut s, 31.0);
    let line = friend_gone(&mut s);
    assert!(line.contains("has had time to forget it"), "{line}");
    assert!(line.contains("out of view for 30 s"), "{line}");
    assert_eq!(s.take_ghost_lines().len(), 1, "and to the ghost log");
}

#[test]
fn another_player_left_behind_by_a_teleport_is_told_to_the_log() {
    let mut s = with_friend(FAR);
    s.world.schedule_destroy(FRIEND, ServerTime(20.0));
    tick(&mut s, 45.1);
    let line = friend_gone(&mut s);
    assert!(line.contains("no loaded place for 25 s"), "{line}");
    assert!(s.take_ghost_lines().is_empty(), "no ghost");
}

#[test]
fn another_player_the_server_deletes_is_told_to_the_log() {
    let mut s = with_friend(NEXT);
    let body = write_body(&ItemDeleteObject {
        id: FRIEND,
        instance_sequence: 0,
    })
    .expect("encode");
    s.apply_event(
        &SessionEvent::WorldObject {
            opcode: Opcode::ITEM_DELETE_OBJECT,
            body,
        },
        LocalTime(5.0),
    );
    let line = friend_gone(&mut s);
    assert!(line.contains("the server deleted it"), "{line}");
}

#[test]
fn a_monster_taken_out_is_not_told_to_the_log() {
    let mut s = with_monster(FAR);
    s.watch_view(1.0, dungeon(&[]));
    tick(&mut s, 31.0);
    assert!(!holds(&s), "the premise");
    assert!(s.take_player_lines().is_empty());
}
