//! The copy a record is made from, taken a few objects a frame while play goes on.

use super::large::{large, mule, CARRIED, MULE, OTHERS};
use super::*;
use crate::character_backup::gather::{Gather, Work, CHECKS, COPIES, SCANS};

/// The record of `gather`'s copy, gone on with frame by frame until it is whole, `play` changing
/// the world before each frame. How many frames it took.
fn gathered(
    world: &mut World,
    parts: &Parts,
    mut play: impl FnMut(usize, &mut World),
) -> (Value, usize) {
    let mut gather = Gather::new(world, Occasion::Periodic).unwrap();
    for frame in 0.. {
        play(frame, world);
        if gather.step(world, parts).1 {
            let (copy, parts) = gather.done();
            return (recorded(&copy, &parts), frame + 1);
        }
        assert!(frame < 10_000, "never whole");
    }
    unreachable!()
}

fn recorded(world: &World, parts: &Parts) -> Value {
    let (wall, rest) = (1_765_000_000, &mut || {});
    let mut r = record::record(world, &about(), Occasion::Periodic, wall, 5.0, rest).unwrap();
    record::add_parts(&mut r, world, parts, rest);
    r
}

/// Move `id` to the end of `to`'s list, as the server's answer to a move does.
fn move_item(world: &mut World, id: ObjectId, from: ObjectId, to: ObjectId) {
    let lists = &mut world.tables.inventories;
    lists.get_mut(from).unwrap().items.retain(|i| *i != id);
    lists.get_mut(to).unwrap().items.push(id);
    let w = world.tables.weenies.get_mut(id).unwrap();
    w.pwd.container_id = Some(to);
}

fn stack(world: &mut World, id: ObjectId, n: u16) {
    let w = world.tables.weenies.get_mut(id).unwrap();
    w.pwd.stack_size = Some(n);
}

#[test]
fn no_frame_does_more_than_a_few_objects_of_a_large_character() {
    let mut world = large();
    let mut writer = Writer {
        target: Some(target(&temp("bounded"))),
        ..Writer::default()
    };
    writer.set_part("dreamweave_mule", &mule());
    let buckets = world.tables.weenies.num_buckets();
    let longest = (0..buckets).map(|b| world.tables.weenies.bucket(b).count());
    let longest = longest.max().unwrap();
    let mut gather = Gather::new(&world, Occasion::Periodic).unwrap();
    let mut all = Work::default();
    loop {
        // Something changes every few frames, as in play.
        if all.copied % 5 == 0 {
            let id = world.inventory(PLAYER).unwrap().items[3];
            stack(&mut world, id, u16::try_from(all.copied % 90).unwrap());
        }
        let (work, done) = gather.step(&world, &writer.parts);
        assert!(work.copied <= COPIES, "{work:?}");
        assert!(work.checked <= CHECKS, "{work:?}");
        assert!(work.scanned < SCANS + longest, "{work:?}");
        assert!(work.copied == 0 || work.scanned == 0, "{work:?}");
        all.copied += work.copied;
        all.scanned += work.scanned;
        if done {
            break;
        }
    }
    assert!(all.copied >= (CARRIED + MULE) as usize);
    assert!(all.scanned >= (CARRIED + OTHERS) as usize);
}

#[test]
fn the_copy_gives_the_record_the_whole_world_does() {
    let mut world = large();
    let mut writer = Writer::default();
    writer.set_part("dreamweave_mule", &mule());
    let whole = recorded(&world, &writer.parts);
    assert_eq!(whole["counts"]["items"], CARRIED);
    assert_eq!(whole["counts"]["assessed"], CARRIED);
    let (r, frames) = gathered(&mut world, &writer.parts, |_, _| {});
    assert!(r == whole, "the frame by frame copy differs");
    assert!(frames > 50, "spread over {frames} frames");
    let (copy, parts) = Gather::whole(&world, &writer.parts, Occasion::Periodic).unwrap();
    assert!(recorded(&copy, &parts) == whole, "the copy at once differs");

    // An item no pack lists yet is found in the world.
    let mut world = character();
    let ring = ObjectId(0x8000_0020);
    add(&mut world, ring, "Ring", 30, Some(SACK));
    let whole = recorded(&world, &Parts::new());
    let (r, _) = gathered(&mut world, &Parts::new(), |_, _| {});
    assert_eq!(r, whole);
    assert_eq!(r["counts"]["items"], 6);
}

#[test]
fn items_that_move_between_packs_meanwhile_are_recorded_once_where_they_are() {
    let mut world = large();
    let packs = world.inventory(PLAYER).unwrap().containers.clone();
    let coins = ObjectId(0x8000_0030);
    let more = ObjectId(0x8000_0031);
    for id in [coins, more] {
        add(&mut world, id, "Pyreal", 273, Some(packs[0]));
        let list = world.tables.inventories.get_mut(packs[0]).unwrap();
        list.items.insert(0, id);
        stack(&mut world, id, 50);
    }
    let parts = Parts::new();
    // One item goes from pack to pack all along, one is sold, one is bought, and some of a stack
    // is moved to another, at frames when they are copied, not yet copied and looked at again.
    let sold = world.inventory(packs[7]).unwrap().items[9];
    let bought = ObjectId(0x8000_0032);
    let mut at = 0;
    let wanderer = world.inventory(packs[0]).unwrap().items[5];
    let (r, frames) = gathered(&mut world, &parts, |frame, world| {
        if frame % 3 == 0 && frame < 130 {
            let to = (at + 1) % packs.len();
            move_item(world, wanderer, packs[at], packs[to]);
            at = to;
        }
        if frame % 7 == 0 && frame < 133 {
            let moved = u16::try_from(frame / 7).unwrap();
            stack(world, coins, 50 - moved);
            stack(world, more, 50 + moved);
        }
        if frame == 60 {
            let list = world.tables.inventories.get_mut(packs[7]).unwrap();
            list.items.retain(|i| *i != sold);
            world.tables.weenies.remove(sold);
        }
        if frame == 120 {
            add(world, bought, "Healing Kit", 9, Some(packs[2]));
            let list = world.tables.inventories.get_mut(packs[2]).unwrap();
            list.items.push(bought);
        }
    });
    assert!(frames > 133, "whole only once play had stopped: {frames}");
    assert!(r == recorded(&world, &parts), "not the world as it was");
    let items = r["items"].as_array().unwrap().iter();
    let ids: Vec<u64> = items.map(|i| i["id"].as_u64().unwrap()).collect();
    let once: std::collections::BTreeSet<u64> = ids.iter().copied().collect();
    assert_eq!(once.len(), ids.len(), "nothing twice");
    assert_eq!(
        ids.len(),
        CARRIED as usize + 2,
        "two stacks, one sold, one bought"
    );
    assert_eq!(entry(&r["items"], wanderer.0)["container"], packs[at].0);
    assert!(!once.contains(&u64::from(sold.0)));
}

#[test]
fn a_record_is_made_though_something_changes_in_every_frame() {
    let mut world = large();
    let id = world.inventory(PLAYER).unwrap().items[3];
    let (r, _) = gathered(&mut world, &Parts::new(), |frame, world| {
        stack(world, id, u16::try_from(frame % 100).unwrap());
    });
    assert_eq!(r["counts"]["items"], CARRIED);
}

#[test]
fn leaving_while_a_periodic_record_is_copied_or_written_leaves_the_log_out_one() {
    let dir = temp("leave-meanwhile");
    let world = large();
    let mut writer = Writer {
        target: Some(target(&dir)),
        ..Writer::default()
    };
    // Still being copied.
    assert!(writer.begin(&world, Occasion::Periodic));
    writer.step(&world);
    writer.leave(&world, Left::LoggedOff);
    assert!(!writer.gathering());
    writer.finish();
    assert_eq!(read_record(&dir).1["occasion"]["left_by"], "logged-off");

    // Handed on and still being written.
    writer.target = Some(target(&dir));
    assert!(writer.begin(&world, Occasion::Periodic));
    while writer.gathering() {
        writer.step(&world);
    }
    writer.leave(&world, Left::Disconnected);
    writer.finish();
    assert!(!writer.writing());
    assert_eq!(read_record(&dir).1["occasion"]["left_by"], "disconnected");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    // Nothing more once it has left.
    assert!(!writer.begin(&world, Occasion::Periodic));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_periodic_record_that_says_nothing_new_is_not_written() {
    let dir = temp("unchanged");
    let mut world = character();
    let mut writer = Writer {
        target: Some(target(&dir)),
        ..Writer::default()
    };
    let path = record_path(&dir, "Ardent");
    let mut periodic = |world: &World| {
        assert!(writer.write(world, Occasion::Periodic));
        while writer.writing() {
            std::thread::yield_now();
        }
    };
    periodic(&world);
    // The file is marked, to see whether it is written again.
    std::fs::write(&path, b"as it was").unwrap();
    world.appraisal.clock += 300.0;
    periodic(&world);
    assert_eq!(std::fs::read(&path).unwrap(), b"as it was");
    stack(&mut world, GEM, 7);
    move_item(&mut world, GEM, SACK, PLAYER);
    periodic(&world);
    assert_eq!(read_record(&dir).1["occasion"]["kind"], "periodic");
    // Deleted, it is written again.
    std::fs::remove_file(&path).unwrap();
    periodic(&world);
    assert_eq!(read_record(&dir).1["counts"]["items"], 5);
    let _ = std::fs::remove_dir_all(&dir);
}
