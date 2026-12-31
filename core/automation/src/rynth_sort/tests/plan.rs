//! What a pass moves, and what it leaves.

use std::collections::BTreeSet;

use super::*;
use crate::rynth_sort::data::SortSettings;
use crate::rynth_sort::handy::Handy;
use crate::rynth_sort::jobs::{set_job, JobPlan, PackJob};
use crate::rynth_sort::plan::MadeMove;
use crate::rynth_sort::preview::Preview;

fn gem_rule(pack: usize) -> SortRule {
    SortRule::of(pack, &[kinds::GEM], &[])
}

/// Each move as (item, pack it goes to).
fn to(moves: &[SortMove]) -> Vec<(u32, usize)> {
    moves.iter().map(|m| (m.item.id, m.dest)).collect()
}

#[test]
fn new_items_settle_first() {
    let mut p = Planner::default();
    let packs = packs(vec![gem(1, "Ruby")], vec![], vec![]);
    let rules = [gem_rule(1)];
    let mut at = |now, force| {
        let moves = p.plan(Pass {
            packs: &packs,
            rules: &rules,
            scope: Scope::All,
            force,
            now,
            settle_ms: 5000,
            options: Options::default(),
            held: &|_| false,
        });
        (moves.len(), p.view.wait_settle)
    };
    assert_eq!(at(1000, false), (0, 1));
    assert_eq!(at(5999, false), (0, 1));
    assert_eq!(at(6000, false), (1, 0));
    assert_eq!(at(1000, true), (1, 0), "a sort asked for does not wait");
}

#[test]
fn a_full_pack_takes_only_what_joins_a_stack() {
    let taper = |id, n| stack(id, "Taper", kinds::SPELL_COMPONENT, n, 100);
    let mut sack = gems(23, 100);
    sack.push(taper(50, 40));
    let packs = packs(vec![taper(1, 10), gem(2, "Ruby")], sack, vec![]);
    let rules = [SortRule::of(1, &[kinds::GEM, kinds::SPELL_COMPONENT], &[])];
    let mut p = Planner::default();
    let moves = plan(&mut p, &packs, &rules, Scope::Main);
    assert_eq!(to(&moves), [(1, 1)]);
    assert_eq!(moves[0].merge_into, 50);
    assert_eq!((p.view.wait_full, p.view.no_fit.len()), (1, 1));
    assert!(p.view.full.contains(&1));
}

#[test]
fn what_does_not_fit_overflows_to_the_next_pack_with_a_rule() {
    let packs = packs(
        vec![gem(1, "Ruby"), gem(2, "Topaz")],
        gems(24, 100),
        gems(23, 200),
    );
    let rules = [gem_rule(1), gem_rule(2)];
    let mut p = Planner::default();
    assert_eq!(to(&plan(&mut p, &packs, &rules, Scope::All)), [(1, 2)]);
    assert_eq!(p.view.no_fit.len(), 1, "both are full for the second");
    // An overflowed item stays while its first pack is full, and goes back when it has room.
    let mut roomy = packs.clone();
    roomy.sides[0].items.pop();
    roomy.main.items.clear();
    assert_eq!(plan(&mut p, &roomy, &rules, Scope::All).len(), 1);
}

#[test]
fn packs_foci_and_blocked_items_never_move() {
    let packs = packs(
        vec![
            item(1, "Belt Pouch", kinds::CONTAINER),
            item(2, "Foci of Strife", kinds::FOCI),
            gem(3, "Ruby"),
        ],
        vec![],
        vec![],
    );
    let rules = [SortRule::of(
        1,
        &[kinds::CONTAINER, kinds::FOCI, kinds::GEM],
        &[],
    )];
    let mut p = Planner::default();
    p.block(3, 60_000);
    assert!(plan(&mut p, &packs, &rules, Scope::Clean).is_empty());
}

#[test]
fn a_missing_pack_holds_its_items() {
    let packs = packs(vec![gem(1, "Ruby")], vec![], vec![]);
    let mut p = Planner::default();
    assert!(plan(&mut p, &packs, &[gem_rule(5)], Scope::All).is_empty());
    assert_eq!((p.view.wait_no_pack, p.view.issues.len()), (1, 1));
}

#[test]
fn clean_sends_strays_back_and_a_plain_sort_leaves_them() {
    let packs = packs(
        vec![],
        vec![gem(1, "Ruby"), item(2, "Stew", kinds::FOOD)],
        vec![],
    );
    let rules = [gem_rule(1)];
    let mut p = Planner::default();
    assert!(plan(&mut p, &packs, &rules, Scope::All).is_empty());
    assert_eq!(to(&plan(&mut p, &packs, &rules, Scope::Clean)), [(2, 0)]);
}

#[test]
fn emptying_stops_at_a_full_main_pack() {
    let mut packs = packs(gems(101, 1000), gems(2, 1), gems(1, 50));
    let mut p = Planner::default();
    assert_eq!(p.plan_unpack(&packs, None, 0).len(), 1);
    assert!(p.view.main_full);
    packs.main.items.clear();
    assert_eq!(to(&p.plan_unpack(&packs, Some(2), 0)), [(50, 0)]);
}

#[test]
fn stacks_are_joined_then_items_put_in_order_side_packs_first() {
    let pea = |id, n| stack(id, "Pea", kinds::SPELL_COMPONENT, n, 100);
    let packs = packs(
        vec![gem(8, "Zircon"), gem(9, "Agate")],
        vec![pea(1, 30), gem(5, "Ruby"), pea(2, 60), pea(3, 100)],
        vec![],
    );
    let mut p = Planner::default();
    let ordered = Options {
        order: true,
        ..Options::default()
    };
    let moves = plan_with(&mut p, &packs, &[], Scope::All, ordered, &|_| false);
    assert_eq!(moves[0].kind, MoveKind::Stack);
    assert_eq!(
        (moves[0].item.id, moves[0].merge_into),
        (1, 2),
        "the smaller joins"
    );
    assert_eq!((moves[1].kind, moves[1].dest), (MoveKind::Reorder, 0));
    // Told to leave order alone, only the join is left.
    let moves = plan(&mut p, &packs, &[], Scope::All);
    assert_eq!(moves.len(), 1);
    // A stack the player is using neither goes nor takes.
    assert!(plan_with(
        &mut p,
        &packs,
        &[],
        Scope::All,
        Options::default(),
        &|id| id == 2
    )
    .is_empty());
}

#[test]
fn items_the_player_uses_stay() {
    let packs = packs(vec![gem(1, "Ruby"), gem(2, "Topaz")], vec![], vec![]);
    let mut p = Planner::default();
    let moves = plan_with(
        &mut p,
        &packs,
        &[gem_rule(1)],
        Scope::All,
        Options::default(),
        &|id| id == 1,
    );
    assert_eq!(to(&moves), [(2, 1)]);
    assert_eq!((p.view.held[0].item.id, p.view.held[0].to), (1, 1));
}

#[test]
fn an_item_is_put_in_order_only_so_often() {
    let packs = packs(vec![], vec![gem(1, "Zircon"), gem(2, "Agate")], vec![]);
    let ordered = Options {
        order: true,
        ..Options::default()
    };
    let mut p = Planner::default();
    let first = plan_with(&mut p, &packs, &[], Scope::All, ordered, &|_| false)[0]
        .item
        .id;
    for _ in 0..6 {
        p.note_reorder(first, 0);
    }
    let next = plan_with(&mut p, &packs, &[], Scope::All, ordered, &|_| false);
    assert!(next.iter().all(|m| m.item.id != first));
}

#[test]
fn handy_items_go_to_the_front_of_the_main_pack() {
    let kit = |id| item(id, "Healing Kit", kinds::HEALING_KIT);
    let packs = packs(
        vec![gem(1, "Agate"), kit(2), gem(3, "Mana Potion")],
        vec![],
        vec![],
    );
    let mut s = SortSettings::default();
    assert!(Handy::of(&s).is_none(), "off until the player turns it on");
    s.handy_front = true;
    assert_eq!(
        s.handy.describe(),
        "healing kits, mana stones, food, potions and elixirs"
    );
    let handy = Options {
        handy: Handy::of(&s),
        ..Options::default()
    };
    let mut p = Planner::default();
    let moves = plan_with(&mut p, &packs, &[], Scope::All, handy, &|_| false);
    assert_eq!((moves[0].item.id, moves[0].place), (2, Some(0)));
    assert_eq!((p.view.to_order, p.view.only_handy), (2, true));
    // In order as well: handy first, each part A to Z.
    let both = Options {
        order: true,
        ..handy
    };
    let moves = plan_with(&mut p, &packs, &[], Scope::All, both, &|_| false);
    assert_eq!((moves[0].item.id, moves[0].place), (1, Some(2)));
    // A side pack's rule still takes a handy item.
    let kits = [SortRule::of(1, &[kinds::HEALING_KIT], &[])];
    assert_eq!(
        to(&plan_with(
            &mut p,
            &packs,
            &kits,
            Scope::All,
            handy,
            &|_| false
        )),
        [(2, 1)]
    );
}

#[test]
fn a_job_comes_after_a_name_and_before_a_kind() {
    let packs = packs(
        vec![gem(1, "Ruby"), gem(2, "Black Opal"), gem(3, "Agate")],
        vec![],
        vec![gem(4, "Topaz")],
    );
    let mut jobs: Vec<PackJob> = Vec::new();
    assert!(set_job(
        &mut jobs,
        &packs,
        2,
        Some(JobKind::Sell),
        "ignored"
    ));
    assert!(
        !set_job(&mut jobs, &packs, 2, Some(JobKind::Sell), ""),
        "the same"
    );
    let rules = [SortRule::of(1, &[kinds::GEM], &["Opal"])];
    let answer = |a| JobPlan::new(&jobs, &packs, [(JobKind::Sell, a)].into());
    let sells = answer(JobAnswer::Picks {
        items: BTreeSet::from([1, 2, 4]),
        by: "default.utl".to_owned(),
    });
    let mut p = Planner::default();
    let mut with = |plan: &Option<JobPlan>| {
        let o = Options {
            jobs: plan.as_ref(),
            ..Options::default()
        };
        to(&plan_with(&mut p, &packs, &rules, Scope::Clean, o, &|_| {
            false
        }))
    };
    assert_eq!(with(&sells), [(1, 2), (2, 1), (3, 1)]);
    // With no answer what is in the pack stays, and nothing new goes in.
    let unknown = answer(JobAnswer::Unknown("no profile".to_owned()));
    assert_eq!(with(&unknown), [(1, 1), (2, 1), (3, 1)]);
    // Its job gone, Clean and the kind rule take the item back out.
    assert!(set_job(&mut jobs, &packs, 2, None, ""));
    assert_eq!(
        with(&JobPlan::new(&jobs, &packs, JobAnswers::new())).len(),
        4
    );
}

#[test]
fn putting_back_needs_the_pack_the_room_and_the_item_where_it_was_sent() {
    let made = |item, from_id| MadeMove {
        item,
        from_id,
        to_id: SACK,
        at: 0,
    };
    let packs = packs(vec![gem(3, "Moved since")], gems(2, 1), gems(24, 100));
    let mut p = Planner::default();
    let list = [made(1, ME), made(2, POUCH), made(3, ME), made(9, ME)];
    assert_eq!(to(&p.plan_put_back(&packs, &list, 0)), [(1, 0)]);
    assert_eq!(p.view.wait_full, 1);
    p.plan_put_back(&packs, &[made(1, 0x8000_0099)], 0);
    assert_eq!(p.view.wait_no_pack, 1);
}

#[test]
fn a_preview_moves_nothing_and_lists_only_moves_between_packs() {
    let packs = packs(
        vec![gem(1, "Ruby")],
        vec![item(3, "Zebra", kinds::MISC), item(4, "Ant", kinds::MISC)],
        vec![],
    );
    let ordered = Options {
        order: true,
        ..Options::default()
    };
    let p = Preview::new(&packs, &[gem_rule(1)], ordered, &|_| false, false);
    assert_eq!(to(&p.moves), [(1, 1)]);
    let p = Preview::new(&packs, &[], ordered, &|_| false, false);
    assert!(p.moves.is_empty());
    assert_eq!(p.view.to_order, 1);
}
