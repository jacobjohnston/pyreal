//! Ported from RynthAi's `KitPlannerTests.cs` and `KitRunnerTests.cs`.

use std::collections::BTreeMap;
use std::time::Duration;

use super::*;
use crate::world::Place;

const BANDAGES: u32 = 1;
const COMBINED: u32 = 2;
const HYSSOP: u32 = 3;
const MANDRAKE: u32 = 4;
const KIT: u32 = 5;

fn s(id: u32, part: Part, count: u32) -> Stack {
    Stack {
        id,
        wcid: part.wcid,
        name: part.name.into(),
        count,
    }
}

fn r() -> &'static Recipe {
    &RECIPES[0]
}

fn healing(buffed: u32, trained: bool) -> impl Fn(u32) -> Skill {
    move |id| {
        if id == HEALING {
            Skill {
                known: true,
                buffed,
                trained,
            }
        } else {
            Skill::default()
        }
    }
}

fn unread(_: u32) -> Skill {
    Skill::default()
}

fn raw(bandages: u32, hyssop: u32, mandrake: u32) -> Vec<Stack> {
    vec![
        s(BANDAGES, SOFT_BANDAGES, bandages),
        s(HYSSOP, TREATED_HYSSOP, hyssop),
        s(MANDRAKE, TREATED_MANDRAKE, mandrake),
    ]
}

#[test]
fn the_retail_chain_is_ace_worlds_items_skill_and_lines() {
    assert_eq!(RECIPES.len(), 1);
    assert_eq!(r().product.wcid, 22449);
    let herbs = &r().steps[0];
    assert_eq!(
        (herbs.source.wcid, herbs.target.wcid, herbs.product.wcid),
        (22448, 22447, 22446)
    );
    assert_eq!(herbs.difficulty, 100);
    let kit = r().last();
    assert_eq!((kit.source.wcid, kit.target.wcid), (22446, 22445));
    assert_eq!(kit.difficulty, 200);
    assert!(r().steps.iter().all(|s| s.skill == HEALING));
    assert!(std::ptr::eq(r().producer(COMBINED_HERBS).unwrap(), herbs));
    assert!(r().producer(SOFT_BANDAGES).is_none());
    let ids: Vec<u32> = r().ingredients().iter().map(|p| p.wcid).collect();
    assert_eq!(ids, [22448, 22447, 22446, 22445]);
    assert!(kit
        .success
        .starts_with("You pack the bandages with the herbs."));
    assert_eq!(
        herbs.fail,
        "You crumble the leaves and they become useless."
    );
}

#[test]
fn the_chance_is_aces_and_the_percent_the_questions_rounding() {
    assert_eq!(percent(200, 200), 50);
    assert_eq!(percent(300, 200), 95);
    assert_eq!(percent(250, 200), 82);
    assert_eq!(percent(150, 200), 18);
    assert_eq!(percent(400, 200), 100);
    assert!(chance(400, 200) < 1.0);
    assert_eq!(percent(0, 200), 0);
    // 1 - 1/(1 + e^0.9), with e^0.9 = 2.45960311115695.
    assert!((chance(230, 200) - (1.0 - 1.0 / (1.0 + 2.459_603_111_156_95))).abs() < 1e-12);
}

#[test]
fn the_pack_makes_what_its_carried_parts_and_herbs_make() {
    assert_eq!(can_make(r(), &[]), 0);
    let carried = vec![
        s(BANDAGES, SOFT_BANDAGES, 5),
        s(COMBINED, COMBINED_HERBS, 3),
    ];
    assert_eq!(can_make(r(), &carried), 3);
    let raw = raw(10, 4, 7);
    assert_eq!(can_make(r(), &raw), 4, "the hyssop runs out");
    let mut mixed = raw.clone();
    mixed.push(s(COMBINED, COMBINED_HERBS, 2));
    assert_eq!(can_make(r(), &mixed), 6);
    mixed[0] = s(BANDAGES, SOFT_BANDAGES, 3);
    assert_eq!(can_make(r(), &mixed), 3, "3 bandages cap it");
    let two = vec![
        s(10, SOFT_BANDAGES, 2),
        s(11, SOFT_BANDAGES, 3),
        s(COMBINED, COMBINED_HERBS, 9),
    ];
    assert_eq!(count(SOFT_BANDAGES, &two), 5);
    assert_eq!(can_make(r(), &two), 5);
    assert_eq!(first_stack(SOFT_BANDAGES, &two), Some(10));
}

#[test]
fn the_kit_goes_first_then_the_herbs_and_never_herbs_without_bandages() {
    let mut pack = vec![
        s(BANDAGES, SOFT_BANDAGES, 2),
        s(COMBINED, COMBINED_HERBS, 1),
        s(HYSSOP, TREATED_HYSSOP, 5),
        s(MANDRAKE, TREATED_MANDRAKE, 5),
    ];
    let n = next(r(), &pack, &healing(350, true), 90);
    assert!(std::ptr::eq(n.step.unwrap(), r().last()));
    assert_eq!(
        (n.source, n.target, n.percent),
        (COMBINED, BANDAGES, Some(99))
    );
    pack.remove(1);
    let n = next(r(), &pack, &healing(350, true), 90);
    assert!(std::ptr::eq(n.step.unwrap(), &r().steps[0]));
    assert_eq!((n.source, n.target), (MANDRAKE, HYSSOP));
    pack.remove(0);
    let n = next(r(), &pack, &healing(350, true), 90);
    assert!(n.step.is_none());
    assert_eq!(n.why, "it is out of Soft Bandages");
    let no_hyssop = vec![
        s(BANDAGES, SOFT_BANDAGES, 4),
        s(MANDRAKE, TREATED_MANDRAKE, 4),
    ];
    assert_eq!(
        next(r(), &no_hyssop, &healing(350, true), 90).why,
        "it is out of Treated Hyssop"
    );
}

#[test]
fn the_floor_an_untrained_skill_and_an_unread_one_stop_it_before_any_combine() {
    let pack = raw(3, 3, 3);
    // At Healing 250 the herbs are 99% and the kit 82%.
    let n = next(r(), &pack, &healing(250, true), 90);
    assert!(n.step.is_none());
    assert!(
        n.why.contains("82%") && n.why.contains("90% floor") && n.why.contains("Healing 250"),
        "{}",
        n.why
    );
    assert!(std::ptr::eq(
        next(r(), &pack, &healing(250, true), 80).step.unwrap(),
        &r().steps[0]
    ));
    assert!(next(r(), &pack, &healing(250, true), 0).step.is_some());
    let n = next(r(), &pack, &healing(400, false), 0);
    assert!(n.step.is_none() && n.why.contains("isn't trained"));
    let n = next(r(), &pack, &unread, 90);
    assert!(n.step.is_none() && n.why.contains("can't be read"));
    let n = next(r(), &pack, &unread, 0);
    assert!(n.step.is_some() && n.percent.is_none());
    assert!(
        next(r(), &pack, &healing(300, true), 150).step.is_none(),
        "the floor is held to 100"
    );
}

#[test]
fn a_stack_with_no_weenie_class_is_matched_by_name_and_another_class_never_is() {
    let pack = vec![
        Stack {
            id: BANDAGES,
            wcid: 0,
            name: "Soft Bandages".into(),
            count: 2,
        },
        Stack {
            id: COMBINED,
            wcid: 0,
            name: "combined hyssop and mandrake".into(),
            count: 2,
        },
    ];
    assert_eq!(can_make(r(), &pack), 2);
    let wrong = vec![
        Stack {
            id: BANDAGES,
            wcid: 99999,
            name: "Soft Bandages".into(),
            count: 2,
        },
        s(COMBINED, COMBINED_HERBS, 2),
    ];
    assert_eq!(can_make(r(), &wrong), 0);
}

#[test]
fn the_plan_rows_and_lines_say_what_the_pack_makes() {
    let mut pack = raw(3, 2, 2);
    pack.push(s(KIT, PLENTIFUL_HEALING_KIT, 1));
    let rows = plan(&pack, &healing(300, true), 90);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!((row.can_make, row.blocked.as_str()), (2, ""));
    assert_eq!(
        parts_text(row),
        "Treated Mandrake 2, Treated Hyssop 2, Combined Hyssop and Mandrake 0, Soft Bandages 3"
    );
    assert_eq!(
        chances_text(row),
        "Combine the herbs 100%, Pack the kit 95%"
    );
    assert!(!row.chances.iter().any(|c| c.under_floor));
    assert_eq!(
        line(row),
        "Plentiful Healing Kit: the pack makes 2 kits (Treated Mandrake 2, Treated Hyssop 2, \
         Combined Hyssop and Mandrake 0, Soft Bandages 3; chance Combine the herbs 100%, Pack the \
         kit 95%)."
    );
    let rows = plan(&pack, &healing(250, true), 90);
    assert!(rows[0].chances[1].under_floor && !rows[0].chances[0].under_floor);
    assert!(line(&rows[0]).contains("It can't start because Pack the kit has a 82% chance"));
    let lost = BTreeMap::from([("Combined Hyssop and Mandrake", 1), ("Soft Bandages", 1)]);
    assert_eq!(
        summary(
            "Plentiful Healing Kit",
            3,
            1,
            &lost,
            "it is out of Soft Bandages"
        ),
        "Made 3 Plentiful Healing Kits, 1 combine failed, losing 1 Combined Hyssop and Mandrake \
         and 1 Soft Bandages. It stopped because it is out of Soft Bandages."
    );
    assert_eq!(
        summary(
            "Plentiful Healing Kit",
            1,
            0,
            &BTreeMap::new(),
            "it made the 1 asked for"
        ),
        "Made 1 Plentiful Healing Kit, no combine failed. It stopped because it made the 1 asked \
         for."
    );
}

/// A run's world: the pack, the character's state and the lines heard.
struct Bench {
    now: Duration,
    pack: Vec<Stack>,
    peace: bool,
    health: Option<u32>,
    place: Option<Place>,
    run_on: bool,
    lines: Vec<String>,
    questions: Vec<Question>,
    room: Option<u32>,
    next_id: u32,
}

impl Bench {
    fn new(pack: Vec<Stack>) -> Self {
        Self {
            now: Duration::from_secs(100),
            pack,
            peace: true,
            health: Some(200),
            place: Some(Place {
                cell: 0xA9B4_0031,
                x: 10.0,
                y: 10.0,
                z: 0.0,
            }),
            run_on: false,
            lines: Vec::new(),
            questions: Vec::new(),
            room: None,
            next_id: 100,
        }
    }

    fn tick(&mut self, k: &mut Kits, skill: &dyn Fn(u32) -> Skill) -> Option<Do> {
        let look = Look {
            now: self.now,
            pack: &self.pack,
            room: self.room,
            skill,
            peace: self.peace,
            health: self.health,
            place: self.place,
            busy: false,
            run_on: self.run_on,
            lines: &self.lines,
            questions: &self.questions,
        };
        let out = k.tick(&look);
        self.lines.clear();
        out
    }

    fn start(&self, k: &mut Kits, limit: u32, auto: bool) -> String {
        let skill = healing(350, true);
        let look = Look {
            now: self.now,
            pack: &self.pack,
            room: self.room,
            skill: &skill,
            peace: self.peace,
            health: self.health,
            place: self.place,
            busy: false,
            run_on: self.run_on,
            lines: &[],
            questions: &[],
        };
        k.start(r(), limit, 90, auto, &look)
    }

    fn take(&mut self, part: Part) {
        let i = self.pack.iter().position(|s| s.wcid == part.wcid).unwrap();
        self.pack[i].count -= 1;
        if self.pack[i].count == 0 {
            self.pack.remove(i);
        }
    }

    fn add(&mut self, part: Part) {
        if let Some(s) = self.pack.iter_mut().find(|s| s.wcid == part.wcid) {
            s.count += 1;
        } else {
            self.next_id += 1;
            self.pack.push(s(self.next_id, part, 1));
        }
    }

    /// The server's answer to `step`: both parts go, the product comes when it works, and its
    /// line is said.
    fn result(&mut self, step: &Combine, worked: bool) {
        self.take(step.source);
        self.take(step.target);
        if worked {
            self.add(step.product);
        }
        self.lines
            .push(if worked { step.success } else { step.fail }.to_owned());
    }

    fn pass(&mut self, d: Duration) {
        self.now += d;
    }
}

/// Run `k` to its end with every combine going `worked`, returning the uses sent.
fn run_out(b: &mut Bench, k: &mut Kits, worked: impl Fn(usize) -> bool) -> Vec<(u32, u32)> {
    let skill = healing(350, true);
    let mut sent = Vec::new();
    for _ in 0..200 {
        if !k.running() {
            break;
        }
        if let Some(Do::UseOn { item, target, .. }) = b.tick(k, &skill) {
            sent.push((item, target));
            let step = if item == MANDRAKE {
                &r().steps[0]
            } else {
                r().last()
            };
            b.pass(Duration::from_millis(300));
            b.result(step, worked(sent.len()));
        }
        b.pass(Duration::from_millis(700));
    }
    sent
}

#[test]
fn two_kits_from_raw_herbs_go_one_combine_at_a_time_and_end_in_one_line() {
    let mut b = Bench::new(raw(2, 2, 2));
    let mut k = Kits::default();
    assert_eq!(b.start(&mut k, 0, false), "");
    let sent = run_out(&mut b, &mut k, |_| true);
    assert_eq!(
        sent,
        [
            (MANDRAKE, HYSSOP),
            (101, BANDAGES),
            (MANDRAKE, HYSSOP),
            (103, BANDAGES)
        ]
    );
    assert_eq!(count(PLENTIFUL_HEALING_KIT, &b.pack), 2);
    assert_eq!(
        k.lines,
        ["Make kits: Made 2 Plentiful Healing Kits, no combine failed. It stopped because it is \
          out of Treated Mandrake."]
    );
    assert_eq!(k.last_stop(), StopKind::Finished);
}

#[test]
fn a_failure_uses_both_items_is_counted_and_the_run_goes_on() {
    let mut b = Bench::new(raw(2, 2, 2));
    let mut k = Kits::default();
    b.start(&mut k, 0, false);
    // The first kit packing fails: its herbs and bandage are lost.
    run_out(&mut b, &mut k, |n| n != 2);
    assert_eq!(count(PLENTIFUL_HEALING_KIT, &b.pack), 1);
    assert!(
        k.lines[0].starts_with(
            "Make kits: Made 1 Plentiful Healing Kit, 1 combine failed, losing 1 Combined \
             Hyssop and Mandrake and 1 Soft Bandages."
        ),
        "{:?}",
        k.lines
    );
}

#[test]
fn nothing_is_combined_in_a_full_pack_unless_a_stack_ends_and_leaves_its_slot() {
    let mut b = Bench::new(raw(5, 5, 5));
    b.room = Some(0);
    let mut k = Kits::default();
    assert_eq!(
        b.start(&mut k, 0, false),
        "a free pack slot is required for the Combined Hyssop and Mandrake"
    );
    // The last mandrake leaves its slot to the herbs, and they leave it to the kit.
    b.pack = raw(5, 5, 1);
    assert_eq!(b.start(&mut k, 0, false), "");
    assert_eq!(run_out(&mut b, &mut k, |_| true).len(), 2);
    assert!(k.lines[0].starts_with("Make kits: Made 1 Plentiful Healing Kit"));
    // A pack that fills on the way ends the run before the next combine.
    b.pack = raw(5, 5, 5);
    b.room = Some(1);
    assert_eq!(b.start(&mut k, 0, false), "");
    let skill = healing(350, true);
    assert!(b.tick(&mut k, &skill).is_some());
    b.result(&r().steps[0], true);
    b.room = Some(0);
    assert_eq!(
        run_out(&mut b, &mut k, |_| true).len(),
        1,
        "the kit in the herbs' slot"
    );
    assert!(k.lines[1].ends_with(
        "It stopped because a free pack slot is required for the Combined Hyssop and Mandrake."
    ));
}

#[test]
fn kits_to_make_stops_the_run_at_its_count() {
    let mut b = Bench::new(raw(5, 5, 5));
    let mut k = Kits::default();
    b.start(&mut k, 1, false);
    let sent = run_out(&mut b, &mut k, |_| true);
    assert_eq!(sent.len(), 2);
    assert!(k.lines[0].ends_with("It stopped because it made the 1 asked for."));
}

#[test]
fn a_run_by_hand_is_refused_with_the_run_on_and_stops_on_it_a_move_a_hit_or_combat_mode() {
    let skill = healing(350, true);
    let mut b = Bench::new(raw(5, 5, 5));
    let mut k = Kits::default();
    b.run_on = true;
    assert!(b
        .start(&mut k, 0, false)
        .contains("only while the run is stopped"));
    b.run_on = false;
    b.peace = false;
    assert!(b.start(&mut k, 0, false).contains("not in peace mode"));
    b.peace = true;
    for (change, why, kind) in [
        (0, "the run was started", StopKind::Other),
        (1, "you moved", StopKind::Danger),
        (2, "you took damage", StopKind::Danger),
        (3, "you left peace mode", StopKind::Danger),
    ] {
        let mut b = Bench::new(raw(5, 5, 5));
        let mut k = Kits::default();
        b.start(&mut k, 0, false);
        assert!(b.tick(&mut k, &skill).is_some());
        match change {
            0 => b.run_on = true,
            1 => b.place.as_mut().unwrap().x += 2.0,
            2 => b.health = Some(150),
            _ => b.peace = false,
        }
        b.tick(&mut k, &skill);
        assert!(!k.running());
        assert!(
            k.lines[0].ends_with(&format!("It stopped because {why}.")),
            "{:?}",
            k.lines
        );
        assert_eq!(k.last_stop(), kind);
    }
}

#[test]
fn a_result_line_after_the_counts_finished_the_step_is_not_counted_again() {
    let skill = healing(350, true);
    let mut b = Bench::new(raw(2, 2, 2));
    let mut k = Kits::default();
    b.start(&mut k, 0, false);
    b.tick(&mut k, &skill);
    // The herbs come before their line.
    b.result(&r().steps[0], true);
    let line = b.lines.split_off(0);
    b.pass(Duration::from_millis(100));
    b.tick(&mut k, &skill);
    assert_eq!(k.status(), "Combined Hyssop and Mandrake made.");
    // The kit's combine goes, then the herbs' line arrives late: it is not the kit's failure.
    b.pass(Duration::from_secs(1));
    assert!(matches!(
        b.tick(&mut k, &skill),
        Some(Do::UseOn { item: 101, .. })
    ));
    b.lines = line;
    b.tick(&mut k, &skill);
    assert!(k.running());
    assert!(k.status().starts_with("Pack the kit"), "{}", k.status());
}

#[test]
fn the_servers_chance_under_the_floor_is_answered_no_and_ends_the_run() {
    let skill = healing(350, true);
    let mut b = Bench::new(raw(2, 2, 2));
    let mut k = Kits::default();
    b.start(&mut k, 0, false);
    b.tick(&mut k, &skill);
    b.questions.push(Question {
        context: 0x44,
        item: MANDRAKE,
        target: HYSSOP,
        percent: Some(97),
    });
    assert_eq!(
        b.tick(&mut k, &skill),
        Some(Do::Answer {
            question: 0x44,
            yes: true
        })
    );
    assert!(k.running());
    b.result(&r().steps[0], true);
    b.questions.clear();
    b.pass(Duration::from_secs(1));
    b.tick(&mut k, &skill);
    b.pass(Duration::from_secs(1));
    b.tick(&mut k, &skill);
    b.questions.push(Question {
        context: 0x45,
        item: 101,
        target: BANDAGES,
        percent: Some(60),
    });
    assert_eq!(
        b.tick(&mut k, &skill),
        Some(Do::Answer {
            question: 0x45,
            yes: false
        })
    );
    assert!(!k.running());
    assert!(k.lines[0].ends_with(
        "It stopped because the server's chance for Pack the kit is 60%, under your 90% floor."
    ));
    assert_eq!(k.last_stop(), StopKind::Refused);
}

#[test]
fn a_when_low_run_goes_only_with_the_run_on_and_its_line_says_the_next_try() {
    let skill = healing(350, true);
    let mut b = Bench::new(raw(2, 2, 2));
    let mut k = Kits::default();
    assert!(b.start(&mut k, 0, true).contains("the run is stopped"));
    b.run_on = true;
    assert_eq!(b.start(&mut k, 5, true), "");
    assert!(k.auto_running());
    b.tick(&mut k, &skill);
    // The run stopped under it: its own kind, and no wait of its own.
    b.run_on = false;
    b.tick(&mut k, &skill);
    assert_eq!(k.last_stop(), StopKind::MacroOff);
    assert!(k.lines[0].starts_with("Make kits when low: Made 0"));
    // Stopped for a hit: the line says when it tries again.
    b.run_on = true;
    let mut k = Kits::default();
    b.start(&mut k, 5, true);
    b.tick(&mut k, &skill);
    b.health = Some(10);
    b.tick(&mut k, &skill);
    assert_eq!(k.last_stop(), StopKind::Danger);
    assert!(
        k.lines[0]
            .ends_with("It stopped because you took damage. Next try in 60 s at the earliest."),
        "{:?}",
        k.lines
    );
}
