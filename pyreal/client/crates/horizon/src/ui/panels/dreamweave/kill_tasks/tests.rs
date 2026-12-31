//! The kill tasks' rows, built field by field and fed as the server sends them.

use super::super::quests::tests::{header, W};
use super::super::quests::{nav_guide, Quests, Watch, UPDATE};
use super::*;

const NOW: u32 = 1_800_000_000;

/// A row of the task `id` in state `state`, credited `ago` seconds before [`NOW`].
fn row(id: &str, state: u8, flags: u8, ago: u32, counters: &[(u16, u16, &str)]) -> W {
    let mut b = W::default()
        .bytes(&[state, flags])
        .u32(NOW - ago)
        .u32(0)
        .u32(if state == 5 { NOW + 7_200 } else { 0 })
        .u8(u8::try_from(counters.len()).unwrap())
        .u8(0)
        .s(id)
        .s(&format!("{id} Hunt (Hunter)"))
        .s("Hunter")
        .s("");
    for (have, need, label) in counters {
        b = b.u16(*have).u16(*need).s(label);
    }
    b
}

fn message(version: u32, (part, parts): (u8, u8), rows: Vec<W>) -> Vec<u8> {
    let n = u16::try_from(rows.len()).unwrap();
    rows.into_iter()
        .fold(header(version, 8, n).u8(part).u8(parts), W::block)
        .0
}

fn heard(messages: &[Vec<u8>]) -> Quests {
    let mut q = Quests::default();
    q.subscribed = true;
    for m in messages {
        assert!(q.hear(UPDATE, m, u64::from(NOW)), "taken");
    }
    q
}

fn ids(q: &Quests) -> Vec<&str> {
    q.kill_tasks.rows.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn a_list_in_parts_shows_once_whole_and_changes_add_replace_and_drop_its_rows() {
    let part = |i, id| message(8, (i, 2), vec![row(id, 2, 2, 60, &[(34, 50, "Olthoi")])]);
    let early = message(8, (0, 0), vec![row("early", 2, 0, 0, &[])]);
    let mut q = heard(&[early, part(0, "a")]);
    assert!(!q.kill_tasks.heard && q.kill_tasks.rows.is_empty());
    q.hear(UPDATE, &part(1, "b"), u64::from(NOW));
    assert!(q.kill_tasks.heard);
    assert_eq!(ids(&q), ["a", "b"]);
    let a = q.kill_tasks.get("a").unwrap();
    assert!(a.directions && !a.any);
    assert_eq!((a.name(), a.npc.as_str()), ("a Hunt", "Hunter"));
    assert_eq!(
        (a.state, a.count()),
        (TaskState::InProgress, Some((34, 50)))
    );
    let change = vec![
        row("a", 0, 0, 0, &[]),
        row("b", 3, 0, 0, &[(50, 50, "Olthoi")]),
        row("c", 2, 0, 0, &[(1, 5, "Drudge")]).u8(9),
    ];
    q.hear(UPDATE, &message(8, (0, 0), change), u64::from(NOW));
    assert_eq!(ids(&q), ["b", "c"]);
    assert_eq!(q.kill_tasks.get("b").unwrap().state, TaskState::Ready);
}

#[test]
fn a_part_out_of_turn_or_a_broken_row_leaves_the_list_as_it_was() {
    let whole = message(8, (0, 1), vec![row("a", 2, 0, 0, &[(1, 5, "x")])]);
    let mut q = heard(std::slice::from_ref(&whole));
    // The end of a list whose start never came.
    q.hear(UPDATE, &message(8, (1, 2), vec![row("b", 2, 0, 0, &[])]), 0);
    assert_eq!(ids(&q), ["a"]);
    for n in 0..whole.len() {
        assert!(!q.hear(UPDATE, &whole[..n], 0), "cut at {n}");
    }
    let nine = [(1, 2, ""); 9];
    for bad in [
        message(8, (0, 1), vec![row("b", 2, 0, 0, &nine)]),
        message(8, (0, 1), vec![row(&"b".repeat(49), 2, 0, 0, &[])]),
        message(8, (2, 2), vec![]),
        message(7, (0, 1), vec![]),
    ] {
        assert!(!q.hear(UPDATE, &bad, 0));
    }
    assert_eq!(ids(&q), ["a"]);
}

/// Parts 1 and 3 of a list of three: the middle one was lost.
#[test]
fn a_list_with_a_part_missing_is_not_taken() {
    let part = |i, id| message(8, (i, 3), vec![row(id, 2, 0, 0, &[])]);
    let q = heard(&[part(0, "a"), part(2, "c")]);
    assert!(!q.kill_tasks.heard && q.kill_tasks.rows.is_empty());
}

#[test]
fn a_count_is_the_fullest_of_any_or_the_sum_of_all() {
    let of = |flags, counters: &[(u16, u16, &str)]| {
        let q = heard(&[message(8, (0, 1), vec![row("a", 2, flags, 0, counters)])]);
        q.kill_tasks.rows[0].count()
    };
    let two = [(12, 50, "Red"), (30, 40, "Blue")];
    assert_eq!(of(1, &two), Some((30, 40)));
    assert_eq!(of(0, &two), Some((42, 90)));
    assert_eq!(of(0, &[(70, 50, "Over")]), Some((50, 50)));
    assert_eq!(of(0, &[]), None);
}

#[test]
fn the_card_s_tasks_are_the_last_credited_by_name_and_old_ones_stay_off() {
    let rows = vec![
        row("d", 2, 0, 10, &[]),
        row("a", 2, 0, 30, &[]),
        row("c", 2, 0, 20, &[]),
        row("old", 2, 0, 8 * 86_400, &[]),
        row("done", 3, 0, 5, &[]),
    ];
    let q = heard(&[message(8, (0, 1), rows)]);
    let (active, more) = q.kill_tasks.active(i64::from(NOW), 2);
    let active: Vec<&str> = active.iter().map(|t| t.id.as_str()).collect();
    assert_eq!((active, more), (vec!["c", "d"], 1));
}

#[test]
fn a_task_asked_for_is_told_and_a_newly_taken_one_brings_the_card_back() {
    let mut q = heard(&[message(8, (0, 1), vec![row("a", 2, 0, 0, &[])])]);
    q.kill_tasks.put_away = true;
    let change = |state, flags| message(8, (0, 0), vec![row("b", state, flags, 0, &[])]);
    q.hear(UPDATE, &change(1, 8), 0);
    assert_eq!(q.kill_tasks.asked.as_deref(), Some("b"));
    assert!(q.kill_tasks.put_away, "not taken yet");
    q.hear(UPDATE, &change(2, 0), 0);
    assert!(!q.kill_tasks.put_away);
}

#[test]
fn the_way_to_a_task_s_npc_ends_when_the_task_moves_on() {
    let list = |state| message(8, (0, 1), vec![row("a", state, 2, 0, &[])]);
    let mut q = heard(&[list(2)]);
    let tasks = &mut q.kill_tasks;
    assert!(!tasks.start_way("b") && tasks.start_way("a") && tasks.showing_way());
    tasks.hear_way(3, &Route::Cleared(4));
    assert!(tasks.showing_way(), "a pin's way");
    tasks.hear_way(WAY, &Route::Cleared(9));
    assert!(tasks.showing_way(), "put off");
    q.hear(UPDATE, &list(2), 0);
    assert!(q.kill_tasks.showing_way(), "the same standing");
    q.hear(UPDATE, &list(3), 0);
    assert_eq!(q.kill_tasks.way, None);
    q.kill_tasks.start_way("a");
    q.kill_tasks.hear_way(WAY, &Route::Cleared(4));
    assert!(!q.kill_tasks.showing_way() && q.kill_tasks.way.is_some());
}

#[test]
fn the_ask_for_a_task_s_way_names_it() {
    let mut watch = Watch::default();
    let ask = watch.ask_guide("Hunt");
    assert_eq!(ask, nav_guide("Hunt", 1));
    let body = [
        &0x4457_0014u32.to_le_bytes()[..],
        &[1, 0, 0, 0, 3, 6, 1, 0, 4, 0],
    ]
    .concat();
    assert_eq!(ask, [&body[..], b"Hunt"].concat());
    assert!(watch.newest(WAY, 1) && !watch.newest(WAY, 2));
    assert!(!watch.newest(5, 1), "the last pin has a slot of its own");
}

/// `q`'s tasks on the Activity card.
fn on_card(q: &Quests) -> Vec<&str> {
    let (active, _) = q.kill_tasks.active(i64::from(NOW), 9);
    active.iter().map(|t| t.id.as_str()).collect()
}

fn change(q: &mut Quests, r: W) {
    assert!(q.hear(UPDATE, &message(8, (0, 0), vec![r]), u64::from(NOW)));
}

#[test]
fn a_hidden_task_stays_off_the_card_while_it_goes_on_and_comes_back_when_shown() {
    let list = |state| {
        message(
            8,
            (0, 1),
            vec![row("a", state, 0, 0, &[]), row("b", 2, 0, 0, &[])],
        )
    };
    let mut q = heard(&[list(2)]);
    q.kill_tasks.set_hidden("a", true);
    assert_eq!(on_card(&q), ["b"]);
    change(&mut q, row("a", 2, 0, 0, &[(2, 5, "x")]));
    change(&mut q, row("c", 2, 0, 0, &[]));
    q.hear(UPDATE, &list(2), 0);
    assert_eq!(on_card(&q), ["b"], "a kill, another task and a list");
    change(&mut q, row("a", 3, 0, 0, &[]));
    assert_eq!(q.kill_tasks.ready(), 0);
    q.kill_tasks.set_hidden("a", false);
    assert_eq!(q.kill_tasks.ready(), 1);
    // The tracker turned off and on again.
    q.kill_tasks.set_hidden("b", true);
    q.kill_tasks.clear();
    q.hear(UPDATE, &list(2), 0);
    assert_eq!(on_card(&q), ["a"]);
}

#[test]
fn a_hidden_task_taken_again_is_back_on_the_card() {
    // Seen turned in, waiting, open again, not taken, or gone.
    for over in [4, 5, 6, 1, 0] {
        let mut q = heard(&[message(8, (0, 1), vec![row("a", 2, 0, 0, &[])])]);
        q.kill_tasks.set_hidden("a", true);
        change(&mut q, row("a", over, 0, 0, &[]));
        change(&mut q, row("a", 2, 0, 0, &[]));
        assert_eq!(on_card(&q), ["a"], "after state {over}");
    }
    // Turned in and taken again elsewhere: only the time of the turn-in tells.
    let mut q = heard(&[message(8, (0, 1), vec![row("a", 2, 0, 0, &[])])]);
    q.kill_tasks.set_hidden("a", true);
    let mut again = row("a", 2, 0, 0, &[]);
    again.0[6..10].copy_from_slice(&NOW.to_le_bytes());
    q.hear(UPDATE, &message(8, (0, 1), vec![again]), 0);
    assert_eq!(on_card(&q), ["a"]);
}

/// The server names a task no guide knows only with its first kill of a login.
#[test]
fn a_hidden_task_no_guide_knows_is_not_taken_anew_by_its_first_kill() {
    let mut q = heard(&[message(8, (0, 1), vec![row("#rats", 2, 4, 0, &[])])]);
    q.kill_tasks.set_hidden("#rats", true);
    q.hear(UPDATE, &message(8, (0, 1), vec![]), 0);
    change(&mut q, row("#rats", 2, 4, 0, &[(3, 5, "Rat")]));
    assert!(on_card(&q).is_empty());
    change(&mut q, row("#rats", 0, 4, 0, &[]));
    change(&mut q, row("#rats", 2, 4, 0, &[(1, 5, "Rat")]));
    assert_eq!(on_card(&q), ["#rats"], "turned in, then taken again");
}
