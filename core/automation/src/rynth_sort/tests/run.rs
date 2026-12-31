//! The loop against a pretend server.

use super::*;
use crate::rynth_sort::controller::{Event, Sorter, Status};
use crate::rynth_sort::gate::{Bot, Gate, LootWatch};
use crate::rynth_sort::moves::backoff_ms;
use crate::rynth_sort::touch::Touch;
use crate::rynth_sort::{Desk, Reply, ScreenAsk, Selected, SortData};

fn sorter(rules: Vec<SortRule>, auto: bool) -> Sorter {
    let mut s = Sorter::new(SortData {
        rules,
        packs_fixed: true,
        ..SortData::default()
    });
    s.data.settings.auto = auto;
    s
}

fn gem_rule() -> Vec<SortRule> {
    vec![SortRule::of(1, &[kinds::GEM], &[])]
}

/// Ticks each 50 ms from `from` up to `to`.
fn run(s: &mut Sorter, w: &mut Server, from: i64, to: i64) {
    let mut now = from;
    while now < to {
        s.tick(w, now);
        now += 50;
    }
}

fn feed(s: &Sorter) -> Vec<&str> {
    s.feed.iter().map(|f| f.text.as_str()).collect()
}

#[test]
fn it_starts_off_and_moves_nothing_by_itself() {
    let mut s = sorter(gem_rule(), SortData::default().settings.auto);
    let mut w = Server::new(packs(vec![gem(1, "Ruby")], vec![], vec![]));
    run(&mut s, &mut w, 0, 20_000);
    assert!(w.sent.is_empty());
    assert_eq!(s.status, Status::Off);
    assert!(s.packs.is_some(), "the window still sees the packs");
}

#[test]
fn auto_sort_tidies_the_packs_then_rests() {
    let mut s = sorter(gem_rule(), true);
    let mut w = Server::new(packs(
        vec![
            gem(1, "Zircon"),
            gem(2, "Agate"),
            item(3, "Stew", kinds::FOOD),
        ],
        vec![gem(4, "Ruby")],
        vec![gem(5, "Beryl")],
    ));
    run(&mut s, &mut w, 0, 30_000);
    assert_eq!(w.names_in(1), ["Agate", "Beryl", "Ruby", "Zircon"]);
    assert_eq!(w.names_in(0), ["Stew"]);
    let sent = w.sent.len();
    run(&mut s, &mut w, 30_000, 90_000);
    assert_eq!(w.sent.len(), sent, "nothing more to do");
    assert_eq!(s.status, Status::Watching);
}

#[test]
fn one_move_at_a_time_with_the_gap_between() {
    let mut s = sorter(gem_rule(), true);
    s.data.settings.settle_secs = 0;
    s.data.settings.gap_ms = 1000;
    let mut w = Server::new(packs(gems(3, 1), vec![], vec![]));
    w.answers.extend([None, None]);
    s.tick(&mut w, 0);
    s.tick(&mut w, 50);
    s.tick(&mut w, 100);
    assert_eq!(w.sent.len(), 1, "the first has no answer yet");
    let mut w = Server::new(packs(gems(3, 1), vec![], vec![]));
    let mut s = sorter(gem_rule(), true);
    s.data.settings.settle_secs = 0;
    s.data.settings.gap_ms = 1000;
    run(&mut s, &mut w, 0, 1000);
    assert_eq!(w.sent.len(), 1);
    run(&mut s, &mut w, 1000, 1200);
    assert_eq!(w.sent.len(), 2);
}

#[test]
fn nothing_goes_while_the_gate_is_shut_or_just_after() {
    let mut s = sorter(gem_rule(), false);
    let mut w = Server::new(packs(vec![gem(1, "Ruby")], vec![], vec![]));
    w.gate.vendor_open = true;
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 1000);
    assert_eq!(s.status, Status::Paused("vendor open"));
    w.gate.vendor_open = false;
    run(&mut s, &mut w, 1000, 2000);
    assert!(w.sent.is_empty(), "it waits a little longer");
    run(&mut s, &mut w, 2000, 4000);
    assert_eq!(w.sent.len(), 1);
}

#[test]
fn what_holds_the_moves() {
    let bot = |b| GateInputs {
        bot: b,
        ..GateInputs::default()
    };
    let fighting = bot(Bot {
        fighting: true,
        ..Bot::default()
    });
    assert_eq!(fighting.reason(false), Some("RynthAi is fighting"));
    assert_eq!(fighting.reason(true), None);
    let buffing = bot(Bot {
        buffing: true,
        fighting: true,
        ..Bot::default()
    });
    assert_eq!(buffing.reason(true), Some("RynthAi is buffing"));
    let mut g = Gate::default();
    assert!(g.evaluate(&GateInputs::default(), false, 0).is_none());
    assert!(g.evaluate(&fighting, false, 100).is_some());
    assert!(g.evaluate(&GateInputs::default(), false, 1599).is_some());
    assert!(g.evaluate(&GateInputs::default(), false, 1600).is_none());
}

#[test]
fn an_open_corpse_counts_only_while_it_changes() {
    let mut l = LootWatch::default();
    assert!(!l.update(None, 0));
    assert!(l.update(Some((7, Some(3))), 100));
    assert!(l.update(Some((7, Some(3))), 4000));
    assert!(l.update(Some((7, Some(3))), 4200), "just after");
    assert!(!l.update(Some((7, Some(3))), 9000), "looted and left open");
    assert!(!l.update(Some((7, None)), 9100), "not known is no change");
    assert!(l.update(Some((7, Some(2))), 9200));
}

#[test]
fn a_refused_item_is_left_alone_and_the_next_waits_longer() {
    assert_eq!(
        [0, 1, 2, 3, 9].map(backoff_ms),
        [0, 2000, 4000, 8000, 30_000]
    );
    let mut s = sorter(gem_rule(), false);
    let mut w = Server::new(packs(vec![gem(1, "Agate"), gem(2, "Ruby")], vec![], vec![]));
    w.answers.push_back(Some(Refusal::Refused));
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 2000);
    assert_eq!((w.sent.len(), s.failed), (1, 1));
    assert_eq!(feed(&s)[0], "Agate: not moved (the server refused it)");
    run(&mut s, &mut w, 2000, 10_000);
    assert_eq!(w.sent.iter().map(|m| m.item.id).collect::<Vec<_>>(), [1, 2]);
    s.start(Scope::All);
    run(&mut s, &mut w, 70_000, 72_000);
    assert_eq!(w.names_in(0).len(), 0, "a minute later it may go");
}

#[test]
fn too_busy_tries_again_and_silence_is_a_failure() {
    let mut s = sorter(gem_rule(), false);
    let mut w = Server::new(packs(vec![gem(1, "Agate")], vec![], vec![]));
    w.answers.push_back(Some(Refusal::TooBusy));
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 5000);
    assert_eq!((w.sent.len(), s.failed, s.moved), (2, 0, 1));

    let mut s = sorter(gem_rule(), false);
    let mut w = Server::new(packs(vec![gem(1, "Agate")], vec![], vec![]));
    w.answers.extend(vec![None; 200]);
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 6000);
    assert_eq!(feed(&s)[0], "Agate: not moved (no answer from the server)");
}

#[test]
fn a_sort_can_be_put_back() {
    let mut s = sorter(gem_rule(), true);
    s.data.settings.order_in_packs = false;
    let mut w = Server::new(packs(gems(3, 1), vec![], vec![gem(9, "Ruby")]));
    assert!(!s.start(Scope::PutBack), "nothing moved yet");
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 5000);
    assert_eq!((w.names_in(1).len(), s.put_back_count()), (4, 4));
    assert!(s.start(Scope::PutBack));
    assert!(!s.data.settings.auto, "or it would sort them again");
    run(&mut s, &mut w, 5000, 10_000);
    assert_eq!((w.names_in(0).len(), w.names_in(2).len()), (3, 1));
    assert_eq!(feed(&s)[0], "Put back 4 items");
    assert_eq!(s.put_back_count(), 0);
}

#[test]
fn the_players_hand_wins() {
    let mut s = sorter(gem_rule(), true);
    let mut w = Server::new(packs(vec![gem(1, "Ruby")], vec![], vec![]));
    run(&mut s, &mut w, 0, 8000);
    assert_eq!(w.names_in(1), ["Ruby"]);
    // Taken back out: left alone for the hold, then sorted again.
    let it = w.take(1);
    w.pack_mut(ME).items.push(it);
    run(&mut s, &mut w, 8000, 60_000);
    assert_eq!(w.names_in(0), ["Ruby"]);
    assert_eq!(
        s.touch.held(1, 10_000, 180_000).map(|h| h.1),
        Some(Touch::Moved)
    );
    run(&mut s, &mut w, 60_000, 200_000);
    assert_eq!(w.names_in(1), ["Ruby"]);
    // With the setting at 0 nothing is left alone.
    s.data.settings.hold_mins = 0;
    let it = w.take(1);
    w.pack_mut(ME).items.push(it);
    run(&mut s, &mut w, 200_000, 212_000);
    assert_eq!(w.names_in(1), ["Ruby"]);
}

#[test]
fn what_counts_as_using_an_item() {
    let mut t = crate::rynth_sort::TouchWatch::default();
    let mut p = packs(vec![gem(1, "Ruby")], vec![], vec![]);
    p.worn.insert(5);
    t.observe(&p, 0);
    let how = |t: &crate::rynth_sort::TouchWatch, id| t.held(id, 1000, 60_000).map(|h| h.1);
    assert_eq!(how(&t, 1), None, "the first read only learns");
    t.selected(1, 100);
    assert_eq!(how(&t, 1), Some(Touch::Selected));
    t.selected(77, 100);
    assert_eq!(how(&t, 77), None, "not in the packs");
    p.worn.clear();
    p.main.items.push(gem(5, "Ring"));
    t.observe(&p, 200);
    assert_eq!(how(&t, 5), Some(Touch::TakenOff));
    p.main.items.push(gem(6, "Looted"));
    t.observe(&p, 300);
    assert_eq!(how(&t, 6), None, "loot is no one's hand");
    t.dropped(1, 400);
    p.main.items.push(gem(7, "Taken"));
    t.observe(&p, 500);
    assert_eq!(how(&t, 7), Some(Touch::PickedUp));
    assert!(t.release(7) && how(&t, 7).is_none());
}

#[test]
fn an_item_sent_from_the_window_goes_first_and_stays() {
    let mut d = Desk::new("World", "Someone", SortData::default());
    d.sorter = sorter(gem_rule(), false);
    let mut w = Server::new(packs(vec![item(1, "Stew", kinds::FOOD)], vec![], vec![]));
    run(&mut d.sorter, &mut w, 0, 100);
    d.ask(ScreenAsk::MoveOnce { pack: 2, item: 1 }, &Selected::Nothing);
    let toast = d.session.toast.clone().expect("a line");
    assert_eq!(
        toast.text,
        "Stew goes to Pouch now and is left alone for 3 min."
    );
    run(&mut d.sorter, &mut w, 100, 1000);
    assert_eq!(w.names_in(2), ["Stew"]);
    assert_eq!(feed(&d.sorter)[0], "Stew -> Pouch (you sent it)");
    assert_eq!(d.sorter.put_back_count(), 0, "it is no sort");
    d.sorter.start(Scope::Clean);
    run(&mut d.sorter, &mut w, 1000, 3000);
    assert_eq!(w.names_in(2), ["Stew"], "Clean leaves it too");
}

#[test]
fn a_full_pack_is_said_once() {
    let mut s = sorter(gem_rule(), true);
    s.data.settings.settle_secs = 0;
    s.data.settings.order_in_packs = false;
    let mut w = Server::new(packs(
        vec![gem(1, "Ruby"), gem(2, "Topaz")],
        gems(24, 100),
        vec![],
    ));
    run(&mut s, &mut w, 0, 10_000);
    let said: Vec<&Event> = s
        .events
        .iter()
        .filter(|e| matches!(e, Event::Say(_)))
        .collect();
    assert_eq!(
        said,
        [&Event::Say(
            "Sack is full: Ruby and Topaz stay where they are.".to_owned()
        )]
    );
    w.pack_mut(ME).items.push(gem(3, "Agate"));
    run(&mut s, &mut w, 10_000, 15_000);
    assert_eq!(
        feed(&s)[0],
        "Sack is full: Ruby, Topaz and Agate stay where they are."
    );
}

#[test]
fn imported_rules_wait_until_the_packs_are_known() {
    let mut s = sorter(gem_rule(), true);
    s.data.packs_fixed = false;
    s.data.imported_from = "RynthSort.json".to_owned();
    s.data.settings.settle_secs = 0;
    let mut w = Server::new(packs(vec![gem(1, "Ruby")], vec![], vec![]));
    run(&mut s, &mut w, 0, 2900);
    assert_eq!((w.sent.len(), s.status), (0, Status::ReadingPacks));
    run(&mut s, &mut w, 2900, 5000);
    assert_eq!(w.names_in(1), ["Ruby"]);
    assert!(s.events.contains(&Event::Save { backup: true }));
    assert_eq!(s.data.rules[0].pack_id, SACK);
}

#[test]
fn putting_items_in_order_is_one_line_that_counts() {
    let mut s = sorter(vec![], false);
    let mut w = Server::new(packs(
        vec![],
        vec![gem(1, "Zircon"), gem(2, "Ruby"), gem(3, "Agate")],
        vec![],
    ));
    s.start(Scope::All);
    run(&mut s, &mut w, 0, 5000);
    assert_eq!(w.names_in(1), ["Agate", "Ruby", "Zircon"]);
    assert_eq!(feed(&s), ["Packs sorted", "2 items put in order in Sack"]);
}

#[test]
fn rsort_answers() {
    let mut d = Desk::new("World", "Someone", SortData::default());
    let mut w = Server::new(packs(vec![gem(1, "Ruby")], vec![], vec![]));
    run(&mut d.sorter, &mut w, 0, 100);
    let none = Selected::Nothing;
    assert_eq!(d.run("", &none), Reply::Window);
    assert_eq!(d.run("on", &none), Reply::Done("Auto-sort on".to_owned()));
    assert_eq!(d.run("off quiet", &none), Reply::Quiet);
    assert!(matches!(d.run("back", &none), Reply::Failed(_)));
    assert!(matches!(d.run("add", &none), Reply::Failed(_)));
    let ruby = Selected::Item(gem(1, "Ruby"));
    assert!(matches!(d.run("add 2", &ruby), Reply::Done(_)));
    assert_eq!(d.sorter.data.rules[0].pack_id, POUCH);
    assert_eq!(
        d.run("status", &none),
        Reply::Done("Someone: auto-sort off, off; 1 rules, 2 side packs, main pack 1/102; moved 0, failed 0 this session.".to_owned())
    );
    assert!(matches!(d.run("unpack 2", &none), Reply::Done(_)));
    assert_eq!(d.sorter.job(), Some(Scope::Unpack(Some(2))));
}
